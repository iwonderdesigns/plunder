#include "autolock.h"
#include "applock.h"
#include <QCoreApplication>
#include <QEvent>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSaveFile>

namespace {
bool valid(int minutes) {
  return minutes == 0 || minutes == 1 || minutes == 5 || minutes == 10 ||
         minutes == 15 || minutes == 30 || minutes == 60;
}
}

AutoLock::AutoLock(const QString &profile, AppLock &guard)
    : path(profile + "/auto-lock.json"), guard(guard), idle(this),
      options{{"enabled", false}, {"minutes", 10}, {"desktop", true}, {"sleep", true}} {
  QFile file(path);
  if (file.exists()) {
    if (file.open(QIODevice::ReadOnly)) {
      const auto saved = QJsonDocument::fromJson(file.read(1024)).object();
      const int minutes = saved.value("minutes").toInt(-1);
      if (valid(minutes) && saved.value("enabled").isBool() && saved.value("desktop").isBool()
          && saved.value("sleep").isBool() &&
          (!saved.value("enabled").toBool() || minutes || saved.value("desktop").toBool()
           || saved.value("sleep").toBool()))
        options = saved.toVariantMap();
      else
        message = tr("Couldn’t read automatic lock settings.");
    } else {
      message = tr("Couldn’t open automatic lock settings.");
    }
    if (!message.isEmpty())
      options["enabled"] = true;
  }
  idle.setTimerType(Qt::PreciseTimer);
  idle.setSingleShot(true);
  connect(&idle, &QTimer::timeout, this, &AutoLock::trigger);
  connect(&guard, &AppLock::changed, this, &AutoLock::schedule);
  qApp->installEventFilter(this);
  schedule();
}

void AutoLock::configure(bool enabled, int minutes, bool desktop, bool sleep) {
  if (!valid(minutes) || (enabled && !minutes && !desktop && !sleep)) {
    message = tr("Choose a lock trigger or turn automatic locking off.");
  } else {
    const QVariantMap next{{"enabled", enabled}, {"minutes", minutes},
                           {"desktop", desktop}, {"sleep", sleep}};
    QSaveFile file(path);
    const auto data = QJsonDocument::fromVariant(next).toJson(QJsonDocument::Compact);
    if (file.open(QIODevice::WriteOnly) && file.write(data) == data.size() && file.commit()) {
      options = next;
      message.clear();
      schedule();
    } else {
      message = tr("Couldn’t save automatic lock settings. Check folder permissions.");
    }
  }
  emit changed();
}

void AutoLock::schedule() {
  idle.stop();
  const int minutes = options.value("minutes").toInt();
  if (!guard.locked() && options.value("enabled").toBool() && minutes)
    idle.start(minutes * 60000);
}

bool AutoLock::eventFilter(QObject *, QEvent *event) {
  // Delivery, repaint and focus changes are not user activity.
  if (idle.isActive() && event->spontaneous()) {
    switch (event->type()) {
    case QEvent::KeyPress:
    case QEvent::MouseButtonPress:
    case QEvent::MouseMove:
    case QEvent::Wheel:
    case QEvent::TouchBegin:
    case QEvent::TouchUpdate:
      idle.start();
      break;
    default:
      break;
    }
  }
  return false;
}

void AutoLock::desktopLocked() {
  if (options.value("desktop").toBool())
    trigger();
}

void AutoLock::sleeping(bool entering) {
  if (entering && options.value("sleep").toBool())
    trigger();
}

void AutoLock::trigger() {
  if (options.value("enabled").toBool())
    guard.lock();
}
