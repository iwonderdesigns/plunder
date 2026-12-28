#include "applock.h"
#include <QFile>
#include <QFileInfo>
#include <QPointer>
#include <QFutureWatcher>
#include <QtConcurrentRun>
#include <cerrno>
#include <sys/stat.h>
#include <unistd.h>

AppLock::AppLock(const QString &profile, Authenticate authenticate, PasswordCheck check)
    : marker(profile + "/desktop.locked"), authenticate(std::move(authenticate)), verify(check) {
  // Another window may lock the profile. Only a successful local authentication
  // can reveal this window, even if the marker disappears.
  connect(&watcher, &QFileSystemWatcher::directoryChanged, this, &AppLock::checkMarker);
  watchProfile();
}

void AppLock::watchProfile() {
  // On first launch the service creates the private directory after startup.
  if (watcher.directories().isEmpty())
    watcher.addPath(QFileInfo(marker).absolutePath());
  checkMarker();
}

void AppLock::checkMarker() {
  struct stat info {};
  if (!sealed && (::lstat(QFile::encodeName(marker).constData(), &info) == 0 ||
                  errno != ENOENT)) {
    sealed = true;
    emit changed();
  }
}

bool AppLock::lock() {
  if (sealed) {
    if (pending)
      relocked = true;
    return true;
  }
  QFile file(marker);
  if (!file.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
    // Protect this session even when the disk cannot persist the marker.
    checkMarker();
    if (!sealed) {
      sealed = true;
      emit changed();
      return false;
    }
    return true;
  }
  file.close();
  sealed = true;
  emit changed();
  return true;
}

void AppLock::unlock(const QString &password) {
  if (!sealed || pending || (verify && password.isEmpty()))
    return;
  pending = true;
  relocked = false;
  rejected = false;
  emit changed();
  auto finish = [self = QPointer<AppLock>(this)](bool success) {
    if (!self || !self->pending)
      return;
    self->pending = false;
    if (success && !self->relocked && (::unlink(QFile::encodeName(self->marker).constData()) == 0 ||
                    errno == ENOENT))
      self->sealed = false;
    self->rejected = self->sealed;
    emit self->changed();
  };
  if (!verify) {
    authenticate(finish);
    return;
  }
  auto *watch = new QFutureWatcher<bool>(this);
  connect(watch, &QFutureWatcher<bool>::finished, this, [watch, finish] {
    watch->deleteLater();
    finish(watch->result());
  });
  watch->setFuture(QtConcurrent::run([check = verify, bytes = password.toUtf8()]() mutable {
    const bool accepted = check(bytes);
    bytes.fill(0);
    return accepted;
  }));
}
