#include "login.h"
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QSaveFile>
#include <QStandardPaths>
#include <QXmlStreamWriter>

namespace {
constexpr auto name = "com.iwonderdesigns.plunder.login";
constexpr auto oldName = "org.plunder.preview";

QString entryPath(LoginStartup::Format format, const QString &config, const char *id) {
  const auto file = config + (format == LoginStartup::LaunchAgent ? "/LaunchAgents/" : "/autostart/") + id;
  return file + (format == LoginStartup::LaunchAgent ? ".plist" : ".desktop");
}

QByteArray agent(const QString &exe, const char *label) {
  QByteArray data;
  QXmlStreamWriter xml(&data);
  xml.writeStartDocument();
  xml.writeStartElement("plist");
  xml.writeAttribute("version", "1.0");
  xml.writeStartElement("dict");
  xml.writeTextElement("key", "Label");
  xml.writeTextElement("string", label);
  xml.writeTextElement("key", "ProgramArguments");
  xml.writeStartElement("array");
  xml.writeTextElement("string", exe);
  xml.writeTextElement("string", "--background");
  xml.writeEndElement();
  xml.writeTextElement("key", "RunAtLoad");
  xml.writeEmptyElement("true");
  xml.writeEndDocument();
  return xml.hasError() ? QByteArray() : data;
}

QByteArray desktopEntry(QString exe) {
  // Exec quoting is decoded after desktop-file string escaping.
  exe.replace("\\", "\\\\").replace("\"", "\\\"").replace("$", "\\$")
      .replace("`", "\\`").replace("%", "%%").replace("\\", "\\\\");
  return "[Desktop Entry]\nType=Application\nName=Plunder\nExec=\"" +
         exe.toUtf8() + "\" --background\nTerminal=false\n";
}

bool holds(const QString &path, const QByteArray &expected) {
  QFile file(path);
  const QFileInfo info(file);
  return !info.isSymLink() && info.isFile() && file.open(QIODevice::ReadOnly) &&
         file.read(expected.size() + 1) == expected;
}
} // namespace

LoginStartup LoginStartup::current() {
  const QString exe = QCoreApplication::applicationFilePath();
  const QString platform = QGuiApplication::platformName();
  const bool personal = !qEnvironmentVariableIsSet("PLUNDER_RUNTIME_DIR") &&
                        !qEnvironmentVariableIsSet("PLUNDER_DISPOSABLE_SAMPLE") &&
                        !qEnvironmentVariableIsSet("OMARCHY_LOOK_SCREENSHOT");
#ifdef Q_OS_MACOS
  const bool installed = exe.startsWith("/Applications/") ||
                         exe.startsWith(QDir::homePath() + "/Applications/");
  return {LaunchAgent, personal && installed && platform == "cocoa" ? exe : QString(),
          QDir::homePath() + "/Library"};
#else
  const bool installed = QFileInfo(exe).dir().dirName() == "bin";
  return {DesktopEntry, personal && installed && (platform == "wayland" || platform == "xcb")
                            ? exe : QString(),
          QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation)};
#endif
}

LoginStartup::LoginStartup(Format format, QString exe, QString config) {
  if (!QDir::isAbsolutePath(exe) || !QDir::isAbsolutePath(config) ||
      exe.contains('\n') || exe.contains('\r') || exe.contains('\t')) {
    message = tr("Available in the installed app with the default profile.");
    return;
  }
  path = entryPath(format, config, name);
  oldPath = entryPath(format, config, oldName);
  contents = format == LaunchAgent ? agent(exe, name) : desktopEntry(exe);
  // Move the entry an earlier version wrote. Leave one that somebody edited.
  if (holds(oldPath, format == LaunchAgent ? agent(exe, oldName) : contents)) {
    const bool wasMissing = !QFileInfo::exists(path);
    if (wasMissing) {
      QSaveFile file(path);
      if (file.open(QIODevice::WriteOnly) && file.write(contents) == contents.size())
        file.commit();
    }
    // Never leave two entries, which would start Plunder twice.
    if (QFileInfo::exists(path) && !QFile::remove(oldPath) && wasMissing)
      QFile::remove(path);
  }
  refresh();

  // Remember first run separately so deleting the OS entry is a lasting opt-out.
  const QString dir = config + (format == LaunchAgent ? "/Application Support/Plunder" : "/plunder");
  QFile initialized(dir + "/login-initialized");
  if (initialized.exists())
    return;
  if (!QDir().mkpath(dir) || !initialized.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
    path.clear();
    writable = false;
    message = tr("Could not save the login preference.");
    return;
  }
  if (writable && !active)
    setEnabled(true);
}

void LoginStartup::refresh() {
  if (path.isEmpty())
    return;
  const auto missing = [](const QString &file) {
    const QFileInfo info(file);
    return !info.exists() && !info.isSymLink();
  };
  active = !contents.isEmpty() && holds(path, contents);
  writable = !contents.isEmpty() && missing(oldPath) && (active || missing(path));
  message = writable ? QString() : tr("Manage the existing login entry in system settings.");
  emit changed();
}

void LoginStartup::setEnabled(bool value) {
  refresh();
  if (!writable || value == active)
    return;
  bool ok;
  if (value) {
    QSaveFile file(path);
    ok = QDir().mkpath(QFileInfo(path).absolutePath()) && file.open(QIODevice::WriteOnly) &&
         file.write(contents) == contents.size() && file.commit();
  } else {
    ok = QFile::remove(path);
  }
  refresh();
  if (!ok || active != value) {
    message = tr("Could not change login startup. Check folder permissions.");
    emit changed();
  }
}
