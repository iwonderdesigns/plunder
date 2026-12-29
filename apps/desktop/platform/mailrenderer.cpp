#include "mailrenderer.h"
#include "providersetup.h"

#ifdef PLUNDER_WEBENGINE
#include <QBuffer>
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
                  request.resourceType() != QWebEngineUrlRequestInfo::ResourceTypeMainFrame);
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
    if (url.isEmpty() || job->requestUrl() != url || job->requestMethod() != "GET") {
      job->fail(QWebEngineUrlRequestJob::RequestDenied);
      return;
    }
    auto *data = new QBuffer(job);
    data->setData(page);
    data->open(QIODevice::ReadOnly);
    job->reply("text/html", data);
  }

  MailRequests requests;
  QQuickWebEngineProfile profile{this};
  QUrl url;
  QByteArray page;
};

QString stageHtml(MailRenderer *&renderer, QObject *owner, const QString &document) {
  if (qEnvironmentVariableIsSet("QTWEBENGINE_DISABLE_SANDBOX") ||
      qgetenv("QTWEBENGINE_CHROMIUM_FLAGS").contains("--no-sandbox") ||
      qEnvironmentVariableIsSet("QTWEBENGINE_REMOTE_DEBUGGING"))
    return {};
  if (!renderer)
    renderer = new MailRenderer(owner);
  renderer->url = QUrl("plunder-mail://" + QUuid::createUuid().toString(QUuid::WithoutBraces) + "/body");
  renderer->page = R"(<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<style>
body{margin:0;background:white;color:#16181d;font:16px/1.5 system-ui;overflow-wrap:anywhere}
h1{font:bold 28px/36px Georgia,serif;margin:0}
table{max-width:100%;border-collapse:collapse}pre{white-space:pre-wrap}
blockquote{margin:1em 0;padding-left:1em;border-left:3px solid #ddd}
</style><body>)" + document.toUtf8() + "</body>";
  return renderer->url.toString();
}

QObject *ProviderSetup::htmlProfile() const {
  return renderer ? &renderer->profile : nullptr;
}

void ProviderSetup::releaseHtml(const QString &url) {
  if (renderer && renderer->url.toString() == url) {
    renderer->url.clear();
    renderer->page.clear();
  }
}
#else
void initializeMailRenderer() {}
QString stageHtml(MailRenderer *&, QObject *, const QString &) { return {}; }
QObject *ProviderSetup::htmlProfile() const { return nullptr; }
void ProviderSetup::releaseHtml(const QString &) {}
#endif
