#include "profilesettings.h"
#include <QtQml/qqmlregistration.h>
#include "plunder_bridge/src/lib.cxxqt.h"
#include <QFile>
#include <QJsonDocument>
#include <QLockFile>
#include <QSaveFile>
#include <QSettings>

namespace {
QString path(const QString &profile) { return profile + "/settings.toml"; }
constexpr qint64 maxBytes = 256 * 1024;

bool load(QFile &file, QString &text) {
  if (!file.open(QIODevice::ReadOnly) || file.size() > maxBytes) return false;
  const auto bytes = file.read(maxBytes + 1);
  if (file.error() != QFile::NoError || bytes.size() > maxBytes || !bytes.isValidUtf8()) return false;
  text = QString::fromUtf8(bytes);
  return true;
}

// Only consult old files while there is no unified document. Import all
// sections together, even when the first write is just a tab change.
QJsonObject legacy(const QString &profile) {
  QJsonObject groups;
  for (const auto &name : {"reading", "notifications", "auto-lock", "profile-schedule"}) {
    QFile file(profile + "/" + name + ".json");
    if (!file.exists()) continue;
    QString text;
    const auto data = load(file, text) ? QJsonDocument::fromJson(text.toUtf8()) : QJsonDocument{};
    groups[name] = data.isObject() ? QJsonValue(data.object()) : QJsonValue::Null;
  }
  const auto layout = profile + "/mail-layout.ini";
  if (!QFile::exists(layout)) return groups;
  QSettings ini(layout, QSettings::IniFormat);
  QJsonObject tabs, shortcuts;
  for (const auto &key : {"session", "connectedSession"}) {
    const auto session = QJsonDocument::fromJson(ini.value(key).toByteArray());
    if (session.isObject()) tabs[key] = session.object();
  }
  for (const auto &key : {"preset", "keyboardQuit"})
    if (ini.contains(QString("shortcuts/") + key)) shortcuts[key] = ini.value(QString("shortcuts/") + key).toString();
  if (ini.contains("shortcuts/singleKeys"))
    shortcuts["singleKeys"] = ini.value("shortcuts/singleKeys").toBool();
  const auto overrides = QJsonDocument::fromJson(ini.value("shortcuts/overrides").toByteArray());
  if (overrides.isObject()) shortcuts["overrides"] = overrides.object();
  if (!tabs.isEmpty()) groups["tabs"] = tabs;
  if (!shortcuts.isEmpty()) groups["shortcuts"] = shortcuts;
  if (ini.contains("updates/automatic"))
    groups["updates"] = QJsonObject{{"automatic", ini.value("updates/automatic").toBool()}};
  if (ini.status() != QSettings::NoError) groups["tabs"] = QJsonValue::Null;
  return groups;
}
}

ProfileSettings::ProfileSettings(QString profile)
    : directory(std::move(profile)), snapshot(read(directory).toVariantMap()) {}

QJsonObject ProfileSettings::read(const QString &profile) {
  QFile file(path(profile));
  if (!file.exists()) return legacy(profile);
  QString source;
  if (load(file, source)) {
    const auto doc = QJsonDocument::fromJson(parse_profile_settings(source).toUtf8());
    if (doc.isObject()) return doc.object();
  }
  // Distinguish a broken file from first use. Suppress alerts, enable
  // automatic locking and leave all network opt-ins off.
  return {{"notifications", QJsonValue::Null}, {"auto-lock", QJsonValue::Null}};
}

bool ProfileSettings::save(const QString &group, const QVariantMap &changes) {
  return update(directory, group, QJsonObject::fromVariantMap(changes));
}

bool ProfileSettings::update(const QString &profile, const QString &group, const QJsonObject &changes) {
  const auto target = path(profile);
  QLockFile lock(target + ".lock");
  if (!lock.tryLock()) return false;
  QFile current(target);
  QString source;
  QJsonObject patch;
  if (current.exists()) {
    if (!load(current, source)) return false;
  } else {
    patch = legacy(profile);
  }
  auto values = patch.value(group).toObject();
  for (auto it = changes.begin(); it != changes.end(); ++it) values[it.key()] = it.value();
  patch[group] = values;
  const auto json = QJsonDocument(patch).toJson(QJsonDocument::Compact);
  const auto next = patch_profile_settings(source, QString::fromUtf8(json));
  if (next.isEmpty()) return false;
  if (next == source) return true;
  const auto bytes = next.toUtf8();
  QSaveFile output(target);
  return output.open(QIODevice::WriteOnly) && output.setPermissions(QFile::ReadOwner | QFile::WriteOwner)
      && output.write(bytes) == bytes.size() && output.commit();
}
