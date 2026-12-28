#pragma once
#include <QTimer>
#include <QVariantMap>

class AppLock;

class AutoLock final : public QObject {
  Q_OBJECT
  Q_PROPERTY(QVariantMap settings READ settings NOTIFY changed)
  Q_PROPERTY(QString error READ error NOTIFY changed)

public:
  AutoLock(const QString &profile, AppLock &guard);
  QVariantMap settings() const { return options; }
  QString error() const { return message; }
  Q_INVOKABLE void configure(bool enabled, int minutes, bool desktop, bool sleep);

public slots:
  void desktopLocked();
  void sleeping(bool entering);

signals:
  void changed();

private:
  bool eventFilter(QObject *, QEvent *event) override;
  void schedule();
  void trigger();
  QString path;
  AppLock &guard;
  QTimer idle;
  QVariantMap options;
  QString message;
};

// Only the real desktop subscribes to system notifications.
void watchDesktop(AutoLock &policy);
