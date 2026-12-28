#pragma once

#include <QFileSystemWatcher>
#include <functional>

class AppLock final : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool needsPassword READ needsPassword CONSTANT)
  Q_PROPERTY(bool locked READ locked NOTIFY changed)
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(bool failed READ failed NOTIFY changed)
public:
  using Reply = std::function<void(bool)>;
  using Authenticate = std::function<void(Reply)>;
  using PasswordCheck = bool (*)(const QByteArray &);
  AppLock(const QString &profile, Authenticate authenticate, PasswordCheck check = nullptr);
  bool needsPassword() const { return verify != nullptr; }
  bool locked() const { return sealed; }
  bool busy() const { return pending; }
  bool failed() const { return rejected; }
  Q_INVOKABLE void watchProfile();
  Q_INVOKABLE bool lock();
  Q_INVOKABLE void unlock(const QString &password = {});

signals:
  void changed();

private:
  void checkMarker();
  QString marker;
  Authenticate authenticate;
  PasswordCheck verify;
  QFileSystemWatcher watcher;
  bool sealed = false;
  bool pending = false;
  bool rejected = false;
  bool relocked = false;
};

#ifdef Q_OS_MACOS
void authenticateMac(AppLock::Reply reply);
#elif defined(Q_OS_LINUX)
bool authenticateLinux(const QByteArray &password);
#endif
