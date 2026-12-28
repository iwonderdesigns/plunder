#include <QGuiApplication>
#include <QIcon>
#include <QKeySequence>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>

#include "offlinenetwork.h"
#include "sampleservice.h"
#include "theme.h"
#include "translator.h"
#include <optional>

int main(int argc, char *argv[]) {
  // Qt can contact the Wayland desktop portal during construction. Register
  // the desktop ID before that first use of the session bus.
  QGuiApplication::setDesktopFileName("plunder");
  QGuiApplication app(argc, argv);
  app.setApplicationName("Plunder");
  app.setApplicationVersion("0.1.0");

  app.setWindowIcon(QIcon::fromTheme("internet-mail"));

  QQuickStyle::setStyle("Basic");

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
  Theme theme;

  OfflineNetwork network;
  QQmlApplicationEngine engine;
  engine.setNetworkAccessManagerFactory(&network);
  QObject::connect(&translator, &Translator::changed, &engine,
                   &QQmlEngine::retranslate);
  engine.rootContext()->setContextProperty("translator", &translator);
  engine.rootContext()->setContextProperty("theme", &theme);
  engine.setInitialProperties({{"cocoa", app.platformName() == "cocoa"}});
  engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
  if (engine.rootObjects().isEmpty())
    return 1;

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
