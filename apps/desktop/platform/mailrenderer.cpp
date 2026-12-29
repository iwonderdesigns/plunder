#include "mailrenderer.h"
#include "providersetup.h"

#ifdef PLUNDER_WEBENGINE
#include <QBuffer>
#include <QCoreApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QWheelEvent>
#include <QUuid>
#include <QtWebEngineCore/QWebEngineUrlRequestInterceptor>
#include <QtWebEngineCore/QWebEngineUrlRequestJob>
#include <QtWebEngineCore/QWebEngineUrlScheme>
#include <QtWebEngineCore/QWebEngineUrlSchemeHandler>
#include <QtWebEngineQuick/QQuickWebEngineDownloadRequest>
#include <QtWebEngineQuick/QQuickWebEngineProfile>
#include <QtWebEngineQuick/qtwebenginequickglobal.h>

namespace {
constexpr auto scheme = "plunder-mail";

class MailRequests final : public QWebEngineUrlRequestInterceptor {
public:
  using QWebEngineUrlRequestInterceptor::QWebEngineUrlRequestInterceptor;
  void interceptRequest(QWebEngineUrlRequestInfo &request) override {
    request.block(request.requestMethod() != "GET" || request.requestUrl().scheme() != scheme ||
                  (request.resourceType() != QWebEngineUrlRequestInfo::ResourceTypeMainFrame &&
                   request.resourceType() != QWebEngineUrlRequestInfo::ResourceTypeImage));
  }
};
}

void initializeMailRenderer() {
  QWebEngineUrlScheme mail(scheme);
  mail.setSyntax(QWebEngineUrlScheme::Syntax::Host);
  QWebEngineUrlScheme::registerScheme(mail);
  QtWebEngineQuick::initialize();
}

class MailRenderer final : public QWebEngineUrlSchemeHandler {
public:
  explicit MailRenderer(QObject *owner) : QWebEngineUrlSchemeHandler(owner) {
    profile.setOffTheRecord(true);
    profile.setHttpCacheType(QQuickWebEngineProfile::NoCache);
    profile.setPersistentCookiesPolicy(QQuickWebEngineProfile::NoPersistentCookies);
    profile.setUrlRequestInterceptor(&requests);
    profile.installUrlSchemeHandler(scheme, this);
    connect(&profile, &QQuickWebEngineProfile::downloadRequested, this,
            [](QQuickWebEngineDownloadRequest *download) { download->cancel(); });
  }

  void requestStarted(QWebEngineUrlRequestJob *job) override {
    const auto image = rasters.constFind(job->requestUrl());
    const bool body = job->requestUrl() == url;
    if (url.isEmpty() || (!body && image == rasters.cend()) || job->requestMethod() != "GET") {
      job->fail(QWebEngineUrlRequestJob::RequestDenied);
      return;
    }
    auto *data = new QBuffer(job);
    data->setData(body ? page : image.value());
    data->open(QIODevice::ReadOnly);
    job->reply(body ? "text/html" : "image/png", data);
  }

  MailRequests requests;
  QQuickWebEngineProfile profile{this};
  QUrl url;
  QByteArray page;
  QHash<QUrl, QByteArray> rasters;
};

bool ProviderSetup::imageSupport() const {
  return !qEnvironmentVariableIsSet("QTWEBENGINE_DISABLE_SANDBOX") &&
         !qgetenv("QTWEBENGINE_CHROMIUM_FLAGS").contains("--no-sandbox") &&
         !qEnvironmentVariableIsSet("QTWEBENGINE_REMOTE_DEBUGGING");
}

QString stageHtml(MailRenderer *&renderer, ProviderSetup *owner, const QString &document, const QJsonObject &images) {
  if (!owner->imageSupport())
    return {};
  if (!renderer)
    renderer = new MailRenderer(owner);
  renderer->url = QUrl("plunder-mail://" + QUuid::createUuid().toString(QUuid::WithoutBraces) + "/body");
  renderer->rasters.clear();
  auto html = document.toUtf8();
  for (int i = 0; i < 32; ++i) {
    const auto encoded = images.value(QString::number(i)).toString();
    if (encoded.isEmpty()) continue;
    const auto marker = "<!--image-" + QByteArray::number(i) + "-->";
    const auto pos = html.indexOf(marker);
    const auto end = html.indexOf("<!--/image-->", pos);
    if (pos < 0 || end < pos) continue;
    const auto src = renderer->url.resolved(QUrl(QString::number(i)));
    const auto alt = html.mid(pos + marker.size(), end - pos - marker.size()).replace("\"", "&quot;");
    html.replace(pos, end + 13 - pos, "<img src=\"" + src.toEncoded() + "\" alt=\"" + alt + "\">");
    renderer->rasters.insert(src, QByteArray::fromBase64(encoded.toLatin1()));
  }
  renderer->page = R"(<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src plunder-mail:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<style>
body{margin:0;background:white;color:#16181d;font:16px/1.5 system-ui;overflow-wrap:anywhere}
h1{font:bold 28px/36px Georgia,serif;margin:0}
img{max-width:100%;height:auto}table{max-width:100%;border-collapse:collapse}pre{white-space:pre-wrap}
blockquote{margin:1em 0;padding-left:1em;border-left:3px solid #ddd}
</style><body>)" + html + "</body>";
  return renderer->url.toString();
}

// Chromium ignores momentum without the start of a gesture. When the
// outer reader consumed that start, deliver the remaining pixel deltas
// as ordinary wheel input at the same point, without moving focus.
bool ProviderSetup::scrollHtml(QObject *page, QPointF position, int pixels) {
  auto *item = qobject_cast<QQuickItem *>(page);
  if (!item || !item->window() || !item->isVisible() || !pixels) return false;
  auto *window = item->window();
  const auto point = item->mapToScene(position);
  pixels = qBound(-4096, pixels, 4096);
  QWheelEvent event(point, window->mapToGlobal(point), {0, pixels}, {0, pixels * 2},
                    Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
  QCoreApplication::sendEvent(window, &event);
  return event.isAccepted();
}

QObject *ProviderSetup::htmlProfile() const {
  return renderer ? &renderer->profile : nullptr;
}

void ProviderSetup::releaseHtml(const QString &url) {
  if (renderer && renderer->url.toString() == url) {
    renderer->url.clear();
    renderer->page.clear();
    renderer->rasters.clear();
  }
}
#else
void initializeMailRenderer() {}
bool ProviderSetup::imageSupport() const { return false; }
QString stageHtml(MailRenderer *&, ProviderSetup *, const QString &, const QJsonObject &) { return {}; }
bool ProviderSetup::scrollHtml(QObject *, QPointF, int) { return false; }
QObject *ProviderSetup::htmlProfile() const { return nullptr; }
void ProviderSetup::releaseHtml(const QString &) {}
#endif
