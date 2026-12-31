#pragma once
#include <QCoreApplication>
#include <QDir>
#include <QDateTime>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLockFile>
#include <QSaveFile>
#include <QProcess>
#include <QRegularExpression>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include <functional>

// Never change the process environment under an existing service connection.
// Each profile owns its socket, encrypted databases, tray and lock.
class Profiles final : public QObject {
  Q_OBJECT
  Q_PROPERTY(QString current READ current CONSTANT)
  Q_PROPERTY(QStringList names READ names NOTIFY changed)
  Q_PROPERTY(QVariantMap schedule READ schedule NOTIFY changed)
  QString root, name;
  std::function<bool(const QString &, const QString &)> launch;
  static bool valid(const QString &key) {
    static const QRegularExpression re(QStringLiteral("\\A[a-z][a-z0-9-]{0,23}\\z"));
    return key != "default" && re.match(key).hasMatch();
  }
  static bool safe(const QString &path) {
    struct stat st{};
    return ::lstat(QFile::encodeName(path).constData(), &st) == 0 && S_ISDIR(st.st_mode)
        && st.st_uid == geteuid() && !(st.st_mode & 0077);
  }
  QString path(const QString &key) const {
    return key == "default" ? root : root + "/p/" + key;
  }
  QString scheduleFile() const { return path(name) + "/profile-schedule.json"; }
  bool writeSchedule(const QJsonObject &rule) {
    QSaveFile file(scheduleFile());
    const auto data = QJsonDocument(rule).toJson(QJsonDocument::Compact);
    return file.open(QIODevice::WriteOnly) && file.setPermissions(QFile::ReadOwner | QFile::WriteOwner)
        && file.write(data) == data.size() && file.commit();
  }
  static bool start(const QString &directory, const QString &base) {
    QProcess child;
    auto env = QProcessEnvironment::systemEnvironment();
    env.insert("PLUNDER_RUNTIME_DIR", directory);
    env.insert("PLUNDER_PROFILE_BASE", base);
    child.setProcessEnvironment(env);
    child.setProgram(QCoreApplication::applicationFilePath());
    return child.startDetached();
  }
public:
  explicit Profiles(QString directory, QString base = {},
                    std::function<bool(const QString &,const QString &)> opener = start)
      : root(QDir::cleanPath(directory)), name("default"), launch(std::move(opener)) {
    const auto leaf = QFileInfo(root).fileName();
    if (QDir::isAbsolutePath(base) && valid(leaf) && root == base + "/p/" + leaf &&
        safe(base) && safe(base + "/p") && safe(root)) {
      root = base;
      name = leaf;
    }
  }
  QString current() const { return name; }
  QStringList names() const {
    QStringList keys{"default"};
    const auto dir = root + "/p";
    if (safe(root) && safe(dir))
      for (const auto &key : QDir(dir).entryList(QDir::Dirs | QDir::NoDotAndDotDot | QDir::NoSymLinks, QDir::Name))
        if (valid(key) && safe(path(key))) keys.append(key);
    return keys;
  }
  QVariantMap schedule() const {
    QFile file(scheduleFile());
    if (!file.open(QIODevice::ReadOnly)) return {};
    return QJsonDocument::fromJson(file.read(1024)).object().toVariantMap();
  }
  Q_INVOKABLE bool setSchedule(const QString &target, const QString &clock) {
    const auto time = QTime::fromString(clock, "HH:mm");
    if (!safe(path(name)) || (!target.isEmpty() && (target == name || !names().contains(target)
        || !time.isValid() || time.toString("HH:mm") != clock))) return false;
    QLockFile lock(scheduleFile() + ".lock");
    if (!lock.tryLock()) return false;
    QJsonObject rule;
    if (!target.isEmpty()) {
      const auto now = QDateTime::currentDateTime();
      const auto first = now.date().addDays(time <= now.time() ? 1 : 0);
      rule = {{"target",target}, {"time",clock}, {"next",first.toString(Qt::ISODate)}};
    }
    if (!writeSchedule(rule)) return false;
    lock.unlock();
    emit changed();
    return true;
  }
  // Advance before launch so another window or a restart cannot replay the opening.
  bool runDue(const QDateTime &now) {
    if (!now.isValid() || qEnvironmentVariableIsSet("PLUNDER_SAFE_MODE") ||
        !QFile::exists(scheduleFile())) return false;
    QLockFile lock(scheduleFile() + ".lock");
    if (!lock.tryLock()) return false;
    auto rule = QJsonObject::fromVariantMap(schedule());
    const auto day = QDate::fromString(rule["next"].toString(), Qt::ISODate);
    const auto time = QTime::fromString(rule["time"].toString(), "HH:mm");
    if (!day.isValid() || !time.isValid() || now.date() < day || now.time() < time) return false;
    rule["next"] = now.date().addDays(1).toString(Qt::ISODate);
    if (!writeSchedule(rule)) return false;
    lock.unlock();
    emit changed();
    const auto target = rule["target"].toString();
    const bool opened = openProfile(target);
    emit scheduledLaunch(target, opened);
    return opened;
  }
  Q_INVOKABLE void checkSchedule() { runDue(QDateTime::currentDateTime()); }
  Q_INVOKABLE void refresh() { emit changed(); }
  Q_INVOKABLE bool create(const QString &key) {
    if (!valid(key) || !QDir::isAbsolutePath(root) || !safe(root)) return false;
    const auto parent = root + "/p";
    if (!safe(parent) && ::mkdir(QFile::encodeName(parent).constData(),0700) != 0) return false;
    const auto dest = path(key);
    if (!safe(parent) || QFile::encodeName(dest).size()+20 >= int(sizeof(sockaddr_un::sun_path)) ||
        ::mkdir(QFile::encodeName(dest).constData(),0700) != 0) return false;
    emit changed();
    return true;
  }
  Q_INVOKABLE bool openProfile(const QString &key) {
    if (!safe(root) || key == name || !names().contains(key)) return false;
    return launch(path(key),root);
  }
signals:
  void scheduledLaunch(const QString &target, bool opened);
  void changed();
};
