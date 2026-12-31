#pragma once
#include <QLocalServer>
#include <QLockFile>
#include <QMenu>
#include <QQuickWindow>
#include <QSystemTrayIcon>
#include <optional>

class Theme;

// Only the tray-enabled desktop is resident. A second launch requests
// activation without sending any mail, arguments or commands.
class TrayLaunch final : public QObject {
  Q_OBJECT
public:
  enum Result { Owner, Forwarded, Unavailable };
  explicit TrayLaunch(const QString &path);
  Result start(bool activate = true);
signals:
  void requested();
private:
  QString path;
  QLockFile lock;
  QLocalServer server;
};

// Menu construction is separate from registration so the same actions can
// be exercised on a headless builder without a system tray.
class StatusTray final : public QObject {
  Q_OBJECT
public:
  StatusTray(QQuickWindow *window, const Theme &theme);
  bool publish();
  void open();
  void newMail(const QString &sender, const QString &subject) {
    icon.showMessage(sender.isEmpty() ? tr("Plunder") : sender,
                     !subject.isEmpty() ? subject : sender.isEmpty() ? tr("New mail") : tr("(No subject)"));
  }
  QMenu &menu() { return actions; }

private slots:
  void refresh();

private:
  void invoke(const QString &command);
  QQuickWindow *window;
  QMenu actions;
  QSystemTrayIcon icon;
  QIcon envelope;
  std::optional<int> previous;
};
