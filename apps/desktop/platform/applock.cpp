#include "applock.h"
#include <QFile>
#include <QFileInfo>
#include <QPointer>
#include <cerrno>
#include <sys/stat.h>
#include <unistd.h>

AppLock::AppLock(const QString &profile, Authenticate authenticate)
    : marker(profile + "/desktop.locked"), authenticate(std::move(authenticate)) {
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
  if (sealed)
    return true;
  QFile file(marker);
  if (!file.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
    checkMarker();
    return sealed;
  }
  file.close();
  sealed = true;
  emit changed();
  return true;
}

void AppLock::unlock() {
  if (!sealed || pending)
    return;
  pending = true;
  rejected = false;
  emit changed();
  authenticate([self = QPointer<AppLock>(this)](bool success) {
    if (!self || !self->pending)
      return;
    self->pending = false;
    if (success && (::unlink(QFile::encodeName(self->marker).constData()) == 0 ||
                    errno == ENOENT))
      self->sealed = false;
    self->rejected = self->sealed;
    emit self->changed();
  });
}
