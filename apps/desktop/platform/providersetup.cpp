#include "providersetup.h"
#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>

ProviderSetup::ProviderSetup(QString profile, QString executable)
    : directory(std::move(profile)), program(std::move(executable)) {
  if (program.isEmpty())
    program = QCoreApplication::applicationDirPath() + "/plunderd";
  auto env = QProcessEnvironment::systemEnvironment();
  env.insert("PLUNDER_RUNTIME_DIR", directory);
  process.setProcessEnvironment(env);
  connect(&process, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
    finish(status == QProcess::NormalExit && code == 0);
  });
  connect(&process, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
    if (e == QProcess::FailedToStart)
      finish(false);
  });
}

ProviderSetup::~ProviderSetup() {
  process.disconnect(this);
  cancel();
}

void ProviderSetup::refresh() {
  if (pending)
    return;
  if (!QFileInfo::exists(directory + "/readonly.sqlite")) {
    rows.clear();
    failure.clear();
    emit changed();
    return;
  }
  start({"provider", "status"});
}

void ProviderSetup::add(const QString &alias, const QVariantMap &settings) {
  if (pending)
    return;
  static const QRegularExpression valid("^[A-Za-z0-9-]{1,40}$");
  if (!valid.match(alias).hasMatch()) {
    failure = "alias";
    emit changed();
    return;
  }
  adding = alias;
  start({"provider", "connect", alias},
        QJsonDocument(QJsonObject::fromVariantMap(settings)).toJson(QJsonDocument::Compact));
}

void ProviderSetup::start(const QStringList &args, QByteArray payload) {
  pending = true;
  canceled = false;
  failure.clear();
  emit changed();
  process.start(program, args);
  if (!payload.isEmpty()) {
    process.write(payload);
    payload.fill(0);
  }
  process.closeWriteChannel();
}

void ProviderSetup::cancel() {
  if (pending && !adding.isEmpty()) {
    canceled = true;
    process.kill();
  }
}

void ProviderSetup::finish(bool success) {
  if (!pending)
    return;
  pending = false;
  const auto alias = std::exchange(adding, {});
  const auto out = process.readAllStandardOutput();
  const auto err = process.readAllStandardError();
  if (canceled) {
    refresh();
    return;
  }
  if (!success) {
    // Never expose raw process diagnostics to QML.
    if (err.contains("persistent profile") || err.contains("dedicated PLUNDER"))
      failure = "profile";
    else if (err.contains("Storage"))
      failure = "storage";
    else if (err.contains("Offline"))
      failure = "offline";
    else if (err.contains("already running"))
      failure = "busy";
    else if (err.contains("Authorization"))
      failure = "authorization";
    else
      failure = "invalid";
  } else if (!alias.isEmpty()) {
    rows.append(QVariantMap{{"account",alias},{"status","connected"}});
    emit added();
  } else {
    QVariantList updated;
    for (const auto &line : out.split('\n')) {
      const auto row = QJsonDocument::fromJson(line).object();
      if (row.contains("account"))
        updated.append(row.toVariantMap());
    }
    rows = updated;
  }
  emit changed();
}
