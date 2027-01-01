#include "mailrenderer.h"
#if defined(Q_OS_MACOS) && QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
#include "mailwindow.h"
#endif
#include <QApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QIcon>
#include <QFileInfo>
#include <QStandardPaths>
#include <QKeySequence>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>

#include "applock.h"
#include "providersetup.h"
#include "profiles.h"
#include "draftformats.h"
#include "autolock.h"
#include "login.h"
#ifdef PLUNDER_SPARKLE
#include "updater.h"
#endif
#include "offlinenetwork.h"
#include "sampleservice.h"
#include "statustray.h"
#include "theme.h"
#include "plugincapture.h"
#include "translator.h"
#include <cstdio>
#include <optional>

#ifdef Q_OS_MACOS
int submitNotification();
void installNotifications();
void attachNotifications(QObject *window);
#endif

int main(int argc, char *argv[]) {
  // Answer without a display.
  if (argc == 2 && qstrcmp(argv[1], "--version") == 0) {
    std::puts("plunder-desktop " PLUNDER_VERSION);
    return 0;
  }
#ifdef Q_OS_MACOS
  if (argc == 2 && qstrcmp(argv[1], "--submit-notification") == 0)
    return submitNotification();
  if (!qEnvironmentVariableIsSet("PLUNDER_RUNTIME_DIR") && !qEnvironmentVariableIsSet("OMARCHY_LOOK_SCREENSHOT"))
    installNotifications();
#endif
  // Qt can contact the Wayland desktop portal during construction. Register
  // the desktop ID before that first use of the session bus.
  QGuiApplication::setDesktopFileName("plunder");
  initializeMailRenderer();
  QApplication app(argc, argv);
  app.setApplicationName("Plunder");
  app.setApplicationVersion(PLUNDER_VERSION);

#ifdef Q_OS_LINUX
  app.setWindowIcon(QIcon::fromTheme("plunder", QIcon(":/brand/plunder.png")));
#endif

  QQuickStyle::setStyle("Basic");
  if (argc == 3 && qstrcmp(argv[1], "--plugin-capture") == 0)
    return capturePlugin(app.arguments().last());

  // Installed before anything is translated, and every qsTr() binding is
  // re-evaluated when the Omarchy language changes.
  Translator translator;
  app.installTranslator(&translator);

  std::optional<SampleService> sample;
  if (!qEnvironmentVariableIsEmpty("OMARCHY_LOOK_SCREENSHOT") &&
      !sample.emplace().start()) {
    qCritical("Could not start the isolated capture service");
    return 1;
  }
  const bool background = !sample && app.arguments().contains("--background");
  const auto profile = qEnvironmentVariable("PLUNDER_RUNTIME_DIR",
                                             QDir::homePath() + "/.plunder/preview");
  std::optional<TrayLaunch> launch;
  if (!sample && QSystemTrayIcon::isSystemTrayAvailable()) {
    const auto cache = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
    if (!cache.isEmpty() && QDir().mkpath(cache)) {
      const auto tag = QCryptographicHash::hash(QDir::cleanPath(profile).toUtf8(),
                                                QCryptographicHash::Sha256).toHex().left(16);
      const auto result = launch.emplace(cache + "/tray-" + tag).start(!background);
      if (result == TrayLaunch::Forwarded)
        return 0;
      if (result == TrayLaunch::Unavailable)
        launch.reset();
    }
  }
  std::optional<AppLock> lock;
#ifdef Q_OS_MACOS
  if (!sample)
    lock.emplace(profile, authenticateMac);
#elif defined(Q_OS_LINUX)
  if (!sample)
    lock.emplace(profile, nullptr, authenticateLinux);
#endif
  std::optional<AutoLock> automatic;
  if (lock) {
    automatic.emplace(profile, *lock);
    watchDesktop(*automatic);
  }
  DraftFormats formats;
  ProviderSetup providers(profile);
  Profiles profiles(profile,qEnvironmentVariable("PLUNDER_PROFILE_BASE"));
  auto login = LoginStartup::current();
  Theme theme;

  OfflineNetwork network;
  const bool cocoa = app.platformName() == "cocoa";
  QObject *mailWindow = nullptr;
#if defined(Q_OS_MACOS) && QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
  MailWindow nativeWindow;
  if (cocoa && !qEnvironmentVariableIsSet("PLUNDER_CLASSIC_WINDOW"))
    mailWindow = &nativeWindow;
#endif
  QQmlApplicationEngine engine;
  engine.setNetworkAccessManagerFactory(&network);
  QObject::connect(&translator, &Translator::changed, &engine,
                   &QQmlEngine::retranslate);
  engine.rootContext()->setContextProperty("translator", &translator);
  engine.rootContext()->setContextProperty("theme", &theme);
  bool packagedUpdates = false;
#ifdef Q_OS_LINUX
  packagedUpdates = !sample && app.applicationDirPath() == "/usr/bin" &&
                    QFileInfo::exists("/usr/share/plunder/pacman");
#elif defined(Q_OS_MACOS)
  packagedUpdates = !sample && cocoa && app.applicationDirPath().endsWith("/Plunder.app/Contents/MacOS") &&
                    !QFileInfo::exists(app.applicationDirPath() + "/../Frameworks/Sparkle.framework");
#endif
  engine.setInitialProperties({{"packagedUpdates", packagedUpdates},
                               {"layoutFile", QUrl::fromLocalFile(profile + "/mail-layout.ini")},
                               {"profiles", QVariant::fromValue(&profiles)},
                               {"formats", QVariant::fromValue(&formats)},
                               {"providers", QVariant::fromValue(&providers)},
                               {"cocoa", cocoa},
                               {"mailWindow", QVariant::fromValue(mailWindow)},
                               {"login", QVariant::fromValue(&login)},
                               {"appLock", QVariant::fromValue(lock ? &*lock : nullptr)},
                               {"autoLock", QVariant::fromValue(automatic ? &*automatic : nullptr)},
                               {"startHidden", background}});
  engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
  if (engine.rootObjects().isEmpty())
    return 1;

#ifdef PLUNDER_SPARKLE
  if (cocoa && !sample && QFileInfo::exists(app.applicationDirPath() + "/../Frameworks/Sparkle.framework")) {
    auto *root = engine.rootObjects().first();
    auto *updater = new Updater(root);
    if (updater->loaded())
      root->setProperty("nativeUpdater", QVariant::fromValue(updater));
  }
#endif

#ifdef Q_OS_MACOS
  attachNotifications(engine.rootObjects().first());
#endif
  std::optional<StatusTray> tray;
  if (launch) {
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (window && tray.emplace(window, theme).publish()) {
      QObject::connect(&*launch, &TrayLaunch::requested, &*tray, &StatusTray::open);
      app.setQuitOnLastWindowClosed(false);
    } else {
      launch.reset();
    }
  }

  // Without a tray the detached mail service is the only login process needed.
  if (background && !launch)
    engine.rootObjects().first()->setProperty("exitAfterConnect", true);

  // `omarchy agent look app` runs the app offscreen with these set, to see
  // the window without a display: size it to OMARCHY_LOOK_SIZE when given,
  // press the keys in OMARCHY_LOOK_KEYS through the window's Shortcuts,
  // save it once it has settled, and quit.
  if (const QString shot = qEnvironmentVariable("OMARCHY_LOOK_SCREENSHOT");
      !shot.isEmpty()) {
    const QStringList size =
        qEnvironmentVariable("OMARCHY_LOOK_SIZE").split('x');
    if (auto *window =
            qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst());
        window && size.size() == 2)
      window->resize(size[0].toInt(), size[1].toInt());
    const QStringList keys = qEnvironmentVariable("OMARCHY_LOOK_KEYS")
                                 .split(' ', Qt::SkipEmptyParts);
    for (int i = 0; i < keys.size(); ++i) {
      QTimer::singleShot(
          800 + i * 300, &app, [&engine, key = QKeySequence(keys[i])] {
            for (QObject *shortcut :
                 engine.rootObjects().constFirst()->findChildren<QObject *>()) {
              if (qstrcmp(shortcut->metaObject()->className(),
                          "QQuickShortcut") == 0 &&
                  shortcut->property("enabled").toBool() &&
                  QKeySequence(shortcut->property("sequence").toString()) ==
                      key) {
                QMetaObject::invokeMethod(shortcut, "activated");
                break;
              }
            }
          });
    }
    const int delay =
        qEnvironmentVariableIsSet("OMARCHY_LOOK_DELAY_MS")
            ? qEnvironmentVariableIntValue("OMARCHY_LOOK_DELAY_MS")
            : 1500;
    QTimer::singleShot(800 + keys.size() * 300 + delay, &app, [&engine, shot] {
      if (auto *window =
              qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst()))
        window->grabWindow().save(shot);
      QCoreApplication::quit();
    });
  }

  return app.exec();
}
