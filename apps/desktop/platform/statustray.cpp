#include "statustray.h"
#include "theme.h"
#include <QApplication>
#include <QJSValue>
#include <QFile>
#include <QLocalSocket>
#include <QPainter>
#include <sys/stat.h>

TrayLaunch::TrayLaunch(const QString &path)
    : path(path), lock(path + ".lock") {
  lock.setStaleLockTime(0);
  server.setSocketOptions(QLocalServer::UserAccessOption);
  connect(&server, &QLocalServer::newConnection, this, [this] {
    while (auto *client = server.nextPendingConnection()) {
      client->deleteLater();
      emit requested();
    }
  });
}

TrayLaunch::Result TrayLaunch::start(bool activate) {
  if (!lock.tryLock()) {
    if (!activate && lock.error() == QLockFile::LockFailedError)
      return Forwarded;
    QLocalSocket client;
    client.connectToServer(path);
    return client.waitForConnected(250) ? Forwarded : Unavailable;
  }
  // Never unlink an unrelated file. A crashed owner can leave a stale socket.
  struct stat info {};
  if (::lstat(QFile::encodeName(path).constData(), &info) == 0 &&
      (!S_ISSOCK(info.st_mode) || !QLocalServer::removeServer(path)))
    return Unavailable;
  return server.listen(path) ? Owner : Unavailable;
}

namespace {
QIcon countIcon(int unread, const QIcon &envelope) {
  if (unread == 0)
    return envelope;
  const auto label = unread < 0 ? QStringLiteral("?")
                     : unread > 99 ? QStringLiteral("99+")
                                   : QString::number(unread);
  QPixmap image(64, 64);
  image.fill(Qt::transparent);
  QPainter painter(&image);
  painter.setRenderHint(QPainter::Antialiasing);
  painter.setBrush(QApplication::palette().windowText());
  painter.setPen(Qt::NoPen);
  painter.drawRoundedRect(1, 5, 62, 54, 14, 14);
  QFont font = QApplication::font();
  font.setBold(true);
  font.setPixelSize(label.size() > 2 ? 26 : 38);
  painter.setFont(font);
  painter.setCompositionMode(QPainter::CompositionMode_DestinationOut);
  painter.setPen(Qt::black);
  painter.drawText(image.rect(), Qt::AlignCenter, label);
  painter.end();
  QIcon result(image);
  result.setIsMask(true);
  return result;
}
} // namespace

StatusTray::StatusTray(QQuickWindow *window, const Theme &theme)
    : window(window), theme(theme) {
  const auto icons = theme.assets().value("icons").toMap();
  auto glyph = [&](const QString &name) {
    auto svg = icons.value(name).toString();
    svg.replace("currentColor", actions.palette().windowText().color().name());
    QIcon result(QPixmap::fromImage(QImage::fromData(svg.toUtf8(), "SVG")));
    result.setIsMask(true);
    return result;
  };
  envelope = glyph("mail");
  auto add = [&](const QString &id, const QString &text, const QIcon &symbol = {}) {
    auto *action = actions.addAction(symbol, text);
    action->setObjectName(id);
    action->setMenuRole(QAction::NoRole);
    connect(action, &QAction::triggered, this, [this, id] { invoke(id); });
    return action;
  };
  add("unread", {}, envelope);
  add("status", {}, glyph("refresh-cw"))->setEnabled(false);
  actions.addSeparator();
  add("open", tr("Open Plunder"), glyph("inbox"));
  add("compose", tr("New message"), glyph("square-pen"));
  add("search", tr("Search"), glyph("search"));
  actions.addSeparator();
  add("lock", tr("Lock Plunder"), glyph("lock"));
  add("preferences", tr("Preferences…"), glyph("settings"));
  actions.addSeparator();
  add("quit", tr("Quit Plunder"), glyph("x"));
  icon.setContextMenu(&actions);
  connect(&icon, &QSystemTrayIcon::activated, this, [this](auto reason) {
    if (reason == QSystemTrayIcon::Trigger && !this->window->property("cocoa").toBool())
      open();
  });
  connect(window, SIGNAL(trayStateChanged()), this, SLOT(refresh()));
  refresh();
}

bool StatusTray::publish() {
  if (icon.icon().isNull() || !QSystemTrayIcon::isSystemTrayAvailable())
    return false;
  icon.show();
  return icon.isVisible();
}

void StatusTray::open() { invoke("open"); }

void StatusTray::newMail(const QString &sender, const QString &subject) {
  const auto title = sender.isEmpty() ? tr("Plunder") : sender;
  const auto body = !subject.isEmpty() ? subject
                    : sender.isEmpty() ? tr("New mail") : tr("(No subject)");
  icon.showMessage(title, body, theme.notificationIcon());
}

void StatusTray::invoke(const QString &command) {
  QMetaObject::invokeMethod(window, "trayAction", Q_ARG(QVariant, command));
}

void StatusTray::refresh() {
  const auto state = window->property("trayState").value<QJSValue>();
  const bool locked = state.property("locked").toBool();
  actions.findChild<QAction *>("lock")->setVisible(state.property("canLock").toBool());
  const int unread = state.property("unread").toInt();
  const auto total = tr("%1 unread").arg(unread);
  const auto status = state.property("status").toString();
  const auto details = state.property("details").toString();
  auto *summary = actions.findChild<QAction *>("unread");
  summary->setVisible(unread >= 0);
  summary->setText(locked ? QString() : details.isEmpty() ? total
                                     : total + " · " + QString(details).replace("&", "&&"));
  actions.findChild<QAction *>("status")->setText(status);
  for (auto key : {"compose", "search", "preferences", "quit"})
    actions.findChild<QAction *>(key)->setEnabled(state.property(key).toBool());
  icon.setToolTip(unread < 0 ? tr("Plunder · %1").arg(status)
                            : tr("Plunder · %1\n%2").arg(total, status));
  if (unread != previous) {
    icon.setIcon(locked ? envelope : countIcon(unread, envelope));
    previous = unread;
  }
}
