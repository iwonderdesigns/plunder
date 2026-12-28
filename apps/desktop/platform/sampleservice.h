#pragma once

#include <QCoreApplication>
#include <QProcess>
#include <QTemporaryDir>

// Scope a real, disposable service to an offscreen capture or a Qt test.
// No connection to the user's preview mailbox is made in those modes.
class SampleService {
public:
  bool start() {
    if (!directory.isValid())
      return false;
    qputenv("PLUNDER_DISPOSABLE_SAMPLE", "1");
    qputenv("PLUNDER_RUNTIME_DIR", directory.path().toUtf8());
    process.start(QCoreApplication::applicationDirPath() + "/plunderd",
                  QStringList{});
    return process.waitForReadyRead(5000) &&
           process.readLine().startsWith("Plunder sample service ready");
  }

  ~SampleService() {
    if (process.state() != QProcess::NotRunning) {
      process.terminate();
      if (!process.waitForFinished(3000)) {
        process.kill();
        process.waitForFinished();
      }
    }
    if (disposable.isNull())
      qunsetenv("PLUNDER_DISPOSABLE_SAMPLE");
    else
      qputenv("PLUNDER_DISPOSABLE_SAMPLE", disposable);
    if (previous.isNull())
      qunsetenv("PLUNDER_RUNTIME_DIR");
    else
      qputenv("PLUNDER_RUNTIME_DIR", previous);
  }

private:
  QByteArray disposable = qgetenv("PLUNDER_DISPOSABLE_SAMPLE");
  QByteArray previous = qgetenv("PLUNDER_RUNTIME_DIR");
  QTemporaryDir directory;
  QProcess process;
};
