#include "autolock.h"
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>

namespace {
constexpr auto login = "org.freedesktop.login1";
constexpr auto manager = "/org/freedesktop/login1";
constexpr auto session = "org.freedesktop.login1.Session";
constexpr auto properties = "org.freedesktop.DBus.Properties";

class SessionEvents final : public QObject {
  Q_OBJECT
public:
  explicit SessionEvents(AutoLock &policy) : QObject(&policy), policy(policy) {
    auto bus = QDBusConnection::systemBus();
    bus.connect(login, manager, "org.freedesktop.login1.Manager", "PrepareForSleep",
                &policy, SLOT(sleeping(bool)));
    QDBusConnection::sessionBus().connect("org.freedesktop.ScreenSaver",
        "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver",
        "ActiveChanged", this, SLOT(active(bool)));

    // Match the current session's object path, not other users on the seat.
    auto request = QDBusMessage::createMethodCall(login, manager,
        "org.freedesktop.login1.Manager", "GetSession");
    request << qEnvironmentVariable("XDG_SESSION_ID", "auto");
    auto *lookup = new QDBusPendingCallWatcher(bus.asyncCall(request), this);
    connect(lookup, &QDBusPendingCallWatcher::finished, this, [this, lookup] {
      QDBusPendingReply<QDBusObjectPath> result = *lookup;
      lookup->deleteLater();
      if (result.isError())
        return;
      const auto path = result.value().path();
      auto system = QDBusConnection::systemBus();
      system.connect(login, path, session, "Lock", &this->policy, SLOT(desktopLocked()));
      system.connect(login, path, properties, "PropertiesChanged", this,
                     SLOT(changed(QString,QVariantMap,QStringList)));
      auto get = QDBusMessage::createMethodCall(login, path, properties, "Get");
      get << QString(session) << QStringLiteral("LockedHint");
      auto *initial = new QDBusPendingCallWatcher(system.asyncCall(get), this);
      connect(initial, &QDBusPendingCallWatcher::finished, this, [this, initial] {
        QDBusPendingReply<QDBusVariant> value = *initial;
        initial->deleteLater();
        if (!value.isError())
          active(value.value().variant().toBool());
      });
    });
  }

private slots:
  void active(bool locked) {
    if (locked)
      policy.desktopLocked();
  }
  void changed(const QString &interface, const QVariantMap &values, const QStringList &) {
    if (interface == session)
      active(values.value("LockedHint").toBool());
  }

private:
  AutoLock &policy;
};
}

void watchDesktop(AutoLock &policy) { new SessionEvents(policy); }

#include "session_linux.moc"
