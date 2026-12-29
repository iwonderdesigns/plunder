#pragma once
#include <QCoreApplication>
#include <QDir>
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
  void changed();
};
