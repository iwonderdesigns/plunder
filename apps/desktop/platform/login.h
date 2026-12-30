#pragma once

#include <QObject>

class LoginStartup : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool enabled READ enabled NOTIFY changed)
  Q_PROPERTY(bool available READ available NOTIFY changed)
  Q_PROPERTY(QString help READ help NOTIFY changed)

public:
  enum Format { LaunchAgent, DesktopEntry };
  LoginStartup(Format format, QString executable, QString config);
  static LoginStartup current();
  bool enabled() const { return active; }
  bool available() const { return writable; }
  QString help() const { return message; }
  Q_INVOKABLE void refresh();
  Q_INVOKABLE void setEnabled(bool value);

signals:
  void changed();

private:
  QString path, oldPath;
  QByteArray contents;
  bool active = false;
  bool writable = false;
  QString message;
};
