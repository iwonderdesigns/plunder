#include "mailrenderer.h"
#if defined(Q_OS_MACOS) && QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
#include "mailwindow.h"
#endif
#include <QBuffer>
#include <QtTest/qtestwheel.h>
#include <QApplication>
#include "profiles.h"
#include "profilesettings.h"
#include <QSettings>
#include "autolock.h"
#include "applock.h"
#include "captureshortcut.h"
#include "providersetup.h"
#include "draftformats.h"
#include "login.h"
#include "offlinenetwork.h"
#include "sampleservice.h"
#include "statustray.h"
#include <QTcpServer>
#include <QLocalServer>
#include <QLocalSocket>
#include "theme.h"
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQmlProperty>
#include <QPainter>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QScopeGuard>
#include <QSet>
#include <QTemporaryDir>
#include <QtTest>
#include <optional>

#ifdef Q_OS_MACOS
void simulateWorkspaceChange(bool sleep);
bool invokeMacMenuItem(const QString &title, const QString &key);
#endif

// The real window with its own theme, collecting any QML warnings.
static QQuickItem *visualChild(QQuickItem *root, const QString &name) {
  if (root->objectName() == name && root->isVisible())
    return root;
  for (auto *item : root->childItems())
    if (auto *match = visualChild(item, name))
      return match;
  return nullptr;
}

// Every string drawn under an item.
static QStringList drawnText(QQuickItem *root) {
  QStringList result;
  if (!root->isVisible())
    return result;
  if (root->inherits("QQuickText"))
    result.append(root->property("text").toString());
  for (auto *item : root->childItems())
    result += drawnText(item);
  return result;
}

struct FixtureFormats final : DraftFormats {
  using DraftFormats::DraftFormats;
  bool spellingAvailable() const override { return true; }
  void checkSpelling(const QString &text, int start, int request) override {
    if (!start && text.endsWith("wrng"))
      emit spellingReady(request, 3, 4, {"wrong"});
    // The test supplies the remaining callback after a subsequent edit.
  }
};

struct Desktop {
  QTemporaryDir dir;
  Theme theme{dir.path()};
  QString settingsPath = dir.filePath("settings.toml");
  std::optional<ProfileSettings> settings;
  FixtureFormats formats{dir.filePath("draft-editor")};
  // Existing command fixtures read until EOF. The session fixture below
  // explicitly uses the same persistent pipe as the bundled provider.
  explicit Desktop(ProviderSetup::ReaderMode mode = ProviderSetup::ReaderMode::OneShot,
                   const QString &shared = {})
      : providers(shared.isEmpty() ? dir.path() : shared,
                  QDir(shared.isEmpty() ? dir.path() : shared).filePath("provider-test"), mode) {}
  ProviderSetup providers;
  QStringList errors;
  OfflineNetwork network;
  QQmlApplicationEngine engine;
  QQuickWindow *win = nullptr;
  QObject *mailWindow = nullptr;

  bool open(bool cocoa = false, LoginStartup *login = nullptr,
            bool background = false, AppLock *lock = nullptr, AutoLock *policy = nullptr, Profiles *profiles = nullptr) {
    engine.setNetworkAccessManagerFactory(&network);
    QObject::connect(&engine, &QQmlEngine::warnings, &engine,
                     [this](const QList<QQmlError> &warnings) {
                       for (const auto &warning : warnings)
                         errors.append(warning.toString());
                     });
    engine.rootContext()->setContextProperty("theme", &theme);
    settings.emplace(QFileInfo(settingsPath).absolutePath());
    engine.setInitialProperties({{"profileSettings", QVariant::fromValue(&*settings)},
                               {"profiles", QVariant::fromValue(profiles)},
                               {"formats", QVariant::fromValue<DraftFormats *>(&formats)},
                               {"providers", QVariant::fromValue(&providers)},
                               {"mailWindow", QVariant::fromValue(mailWindow)},
                               {"cocoa", cocoa}, {"startHidden", background},
                                 {"appLock", QVariant::fromValue(lock)},
                                 {"autoLock", QVariant::fromValue(policy)},
                                 {"login", QVariant::fromValue(login)}});
    engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
    if (engine.rootObjects().isEmpty())
      return false;
    win = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (background || (lock && lock->locked()))
      return win && waitReady();
    // A native test launched from a terminal may be exposed in the background.
    return win && (cocoa ? QTest::qWaitForWindowExposed(win)
                          : QTest::qWaitForWindowActive(win)) && waitReady();
  }
  bool waitReady() {
    return QTest::qWaitFor([this] { return win->property("ready").toBool(); });
  }
  QVariant current(const char *key) {
    return win->property("current")
        .value<QJSValue>()
        .property(key)
        .toVariant();
  }
  QStringList ids() {
    QStringList result;
    const auto rows = win->property("rows").value<QJSValue>();
    for (int i = 0; i < rows.property("length").toInt(); ++i)
      result.append(rows.property(i).property("id").toString());
    return result;
  }
  void call(const char *method) { QMetaObject::invokeMethod(win, method); }
  void call(const char *method, const QVariant &arg) {
    QMetaObject::invokeMethod(win, method, Q_ARG(QVariant, arg));
  }
  QQuickItem *item(const char *name) {
    return win->findChild<QQuickItem *>(name);
  }
  void click(const char *name) {
    auto *target = item(name);
    QVERIFY2(target, name);
    QTest::mouseClick(
        win, Qt::LeftButton, {},
        target->mapToScene(target->boundingRect().center()).toPoint());
  }
  // Pick an entry from the connected mailbox's More menu.
  void choose(const char *name) {
    click("liveMore");
    QTRY_VERIFY(popupVisible("liveMoreMenu"));
    QTRY_VERIFY(item(name)->isVisible() && item(name)->isEnabled());
    click(name);
    QTRY_VERIFY(!popupVisible("liveMoreMenu"));
  }
  bool popupVisible(const char *name) {
    auto *popup = win->findChild<QObject *>(name);
    return popup && popup->property("visible").toBool();
  }
};

static bool plunder(const QStringList &args) {
  QProcess cli;
  cli.start(QCoreApplication::applicationDirPath() + "/plunder", args);
  return cli.waitForFinished(5000) && cli.exitCode() == 0;
}

static QJsonObject reminders() {
  QProcess cli;
  cli.start(QCoreApplication::applicationDirPath() + "/plunder",
            {"--json", "follow-ups"});
  if (!cli.waitForFinished(5000) || cli.exitCode() != 0)
    return {};
  return QJsonDocument::fromJson(cli.readAllStandardOutput()).object();
}

static bool writeImageResponse(const QTemporaryDir &dir, int paragraphs = 0) {
  QImage art(160, 52, QImage::Format_RGB32);
  art.fill(QColor("#d900ab"));
  QByteArray png;
  QBuffer encoded(&png);
  if (!encoded.open(QIODevice::WriteOnly) || !art.save(&encoded, "PNG")) return false;
  QFile response(dir.filePath("image-response"));
  if (!response.open(QIODevice::WriteOnly)) return false;
  response.write(QJsonDocument(QJsonObject{
      {"document", QStringLiteral("<center><h1>The winter issue is here</h1><!--image-0-->Cover<!--/image--></center>")
                       + QStringLiteral("<p>More reading</p>").repeated(paragraphs)},
      {"text", "lab-v1"}, {"imageCount", 2}, {"images", QJsonObject{{"0", QString::fromLatin1(png.toBase64())}}}
  }).toJson(QJsonDocument::Compact));
  return response.flush();
}

static bool hasFixtureImage(QQuickWindow *win, bool includeFading = false) {
  const auto frame = win->grabWindow();
  for (int y = 0; y < frame.height(); y += 5)
    for (int x = 0; x < frame.width(); x += 5) {
      const auto pixel = frame.pixelColor(x, y);
      if (pixel == QColor("#d900ab")) return true;
      // The synthetic raster is the only magenta element in this fixture.
      if (includeFading && pixel.red() - pixel.green() > 40 &&
          pixel.blue() - pixel.green() > 30) return true;
    }
  return false;
}

static bool headersReady(const QSignalSpy &events, const QString &account) {
  return std::any_of(events.cbegin(), events.cend(), [&account](const auto &event) {
    return event.at(0).toString() == "headers" && event.at(1).toString() == account
        && event.at(4).toString().isEmpty();
  });
}

class HeldCheck : public QObject {
  Q_OBJECT
public:
  int requests = 0;
  Q_INVOKABLE void check_updates(int) { ++requests; }
signals:
  void update_result(int mode, QString payload);
};

class DesktopTest : public QObject {
  Q_OBJECT
  std::optional<SampleService> service;

  void measureReader() {
    QCOMPARE(qgetenv("QSG_RENDER_LOOP"), "basic");
    QTemporaryDir profile;
    AppLock lock(profile.path(), [](auto finish) { finish(true); });
    Desktop app(ProviderSetup::ReaderMode::Persistent);
    for (auto name : {"readonly.sqlite", "synthetic-reader"})
      QVERIFY(QFile(app.dir.filePath(name)).open(QIODevice::WriteOnly));
    const bool misses = qEnvironmentVariableIsSet("PLUNDER_READER_MISSES");
    if (misses)
      QVERIFY(QFile(app.dir.filePath("uncached")).open(QIODevice::WriteOnly));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
if test "$2" = status; then
  echo '{"account":"a","generation":"v1","status":"connected"}'
  echo '{"account":"b","generation":"v1","status":"connected"}'
  exit
fi
test "$2" = desktop-reader
echo x >> starts
# Strip the Rust test harness banner and footer from the JSON pipe.
"$PLUNDER_READER_PROBE" --exact latency::desktop_pipe --ignored --quiet --nocapture |
  while IFS= read -r line; do
    case "$line" in '{'*) printf '%s\n' "$line";; esac
  done
touch retired
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open(false, nullptr, false, &lock));
    auto *list = app.item("liveList");
    auto *body = app.item("liveBody");
    auto *progress = app.item("liveProgress");
    QTRY_VERIFY_WITH_TIMEOUT(list && list->hasActiveFocus() && list->property("count").toInt() == 50, 30000);
    qInfo() << app.win->size() << app.win->devicePixelRatio();
    int row = 0;
    const auto measure = [&](const char *phase, int count) {
      for (int i = 0; i < count; ++i) {
        list->forceActiveFocus();
        const auto prefix = QString(misses ? "42-%1 " : "m%1 ").arg(100000 - row);
        QElapsedTimer clock;
        qint64 feedback = -1, content = -1;
        bool pending = false, ready = false;
        QObject observer;
        // With the basic render loop both callbacks run on the GUI thread.
        connect(app.win, &QQuickWindow::afterAnimating, &observer, [&] {
          pending = progress->isVisible();
          ready = body->isVisible() && body->property("text").toString().startsWith(prefix);
        });
        connect(app.win, &QQuickWindow::frameSwapped, &observer, [&] {
          const auto us = clock.nsecsElapsed() / 1000;
          if (feedback < 0 && (pending || ready)) feedback = us;
          if (content < 0 && ready) content = us;
        });
        clock.start();
        QTest::keyClick(app.win, row++ ? Qt::Key_J : Qt::Key_Return);
        QVERIFY(QTest::qWaitFor([&] { return content >= 0; }, 5000));
        if (misses) {
          QVERIFY(feedback >= 0 && feedback < content);
          QVERIFY(content >= 250000);
        }
        qInfo() << phase << feedback << content;
      }
    };
    measure("first", 1);
    measure("idle", 20);
    QFile retired(app.dir.filePath("retired"));
    QCOMPARE(QFileInfo(app.dir.filePath("starts")).size(), 2);
    QTRY_VERIFY_WITH_TIMEOUT(retired.exists(), 70000);
    QVERIFY(retired.remove());
    measure("cold-idle", 1);
    measure("repeat", 1);
    QCOMPARE(QFileInfo(app.dir.filePath("starts")).size(), 4);
    QTRY_VERIFY_WITH_TIMEOUT(retired.exists(), 70000);

    QFile sync(app.dir.filePath("sync"));
    QVERIFY(sync.open(QIODevice::WriteOnly));
    sync.close();
    QProcess writer;
    writer.setWorkingDirectory(app.dir.path());
    writer.start(qEnvironmentVariable("PLUNDER_READER_PROBE"),
                 {"--exact", "latency::desktop_writer", "--ignored"});
    QFile pages(app.dir.filePath("pages"));
    QTRY_VERIFY(pages.exists());
    measure("cold-sync", 1);
    measure("sync", 20);
    QCOMPARE(QFileInfo(app.dir.filePath("starts")).size(), 6);
    QVERIFY(sync.remove());
    QVERIFY(writer.waitForFinished(5000));
    QCOMPARE(writer.exitCode(), 0);
    QVERIFY(pages.open(QIODevice::ReadOnly));
    const int batches = pages.readAll().toInt();
    qInfo() << "sync pages" << batches;
    QVERIFY(batches > 1);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

private slots:
  void init() { QVERIFY(service.emplace().start()); }
  void cleanup() { service.reset(); }

  void inbox() {
    QQuickStyle::setStyle("Basic");
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    Theme theme(dir.path());
    QStringList errors;
    QQmlApplicationEngine engine;
    connect(&engine, &QQmlEngine::warnings, this,
            [&](const QList<QQmlError> &warnings) {
              for (const auto &warning : warnings)
                errors.append(warning.toString());
            });
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
    QCOMPARE(engine.rootObjects().size(), 1);
    auto *win = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(win);
    QVERIFY(QTest::qWaitForWindowActive(win));
    QTRY_VERIFY(win->property("ready").toBool());
    auto *list = win->findChild<QQuickItem *>("conversations");
    QVERIFY(list);
    auto count = [&] { return list->property("count").toInt(); };
    const auto initial = count();
    QVERIFY(initial > 1);
    auto current = [&] { return win->property("current").value<QJSValue>(); };
    QTest::keyClick(win, Qt::Key_J);
    QCOMPARE(win->property("position").toInt(), 1);
    QTest::keyClick(win, Qt::Key_K);
    QCOMPARE(win->property("position").toInt(), 0);
    QTest::keyClick(win, Qt::Key_S);
    QTRY_VERIFY(current().property("starred").toBool());
    QTest::keyClick(win, Qt::Key_E);
    QTRY_COMPARE(count(), initial - 1);
    QTest::keyClick(win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(count(), initial);

    QTest::keyClick(win, Qt::Key_K, Qt::ControlModifier);
    QTRY_VERIFY(!win->property("navigating").toBool());
    QTest::keyClick(win, Qt::Key_E);
    QTest::keyClick(win, Qt::Key_Return);
    QTRY_COMPARE(win->property("query").toString(), QString("e"));
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_COMPARE(count(), initial);

    QTest::keyClick(win, Qt::Key_Comma, Qt::ControlModifier);
    auto *search = win->findChild<QQuickItem *>("preferencesSearch");
    QTRY_VERIFY(search && search->isVisible());
    search->forceActiveFocus();
    QTest::keyClick(win, Qt::Key_A);
    QTest::keyClick(win, Qt::Key_P);
    QTest::keyClick(win, Qt::Key_Return);
    auto *chooser = win->findChild<QQuickItem *>("themeChooser");
    QVERIFY(chooser);
    QTRY_VERIFY(chooser->isVisible());
    chooser->forceActiveFocus();
    QTest::keyClick(win, Qt::Key_Down);
    QTRY_COMPARE(theme.choice(), QString("mac-dark"));
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(win->property("navigating").toBool());

    win->resize(640, 480);
    QTRY_VERIFY(win->property("narrow").toBool());
    QTRY_VERIFY(list->isVisible());
    QTest::keyClick(win, Qt::Key_Return);
    QTRY_VERIFY(!list->isVisible());
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(list->isVisible());
    QTest::keyClick(win, Qt::Key_R, Qt::ControlModifier);
    auto *body = win->findChild<QQuickItem *>("draftBody");
    QVERIFY(body);
    QTRY_VERIFY(body->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_J);
    QTest::keyClick(win, Qt::Key_E);
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(!body->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(body->hasActiveFocus());
    QCOMPARE(body->property("text").toString(), QString("je"));
    auto *save = win->findChild<QQuickItem *>("saveDraft");
    QVERIFY(save);
    QTest::mouseClick(
        win, Qt::LeftButton, {},
        save->mapToScene(save->boundingRect().center()).toPoint());
    QTRY_COMPARE(win->property("view").toString(), QString("drafts"));
    QTRY_COMPARE(current().property("preview").toString(), QString("je"));
    QVERIFY(current().property("body").isUndefined());
    QTest::keyClick(win, Qt::Key_Return);
    QTRY_COMPARE(current().property("body").toString(), QString("je"));
    QVERIFY2(errors.isEmpty(), qPrintable(errors.join('\n')));
  }

  void applicationMenu() {
    Desktop app;
    QVERIFY(app.open());
    auto *commands = app.win->property("commands").value<QObject *>();
    QVERIFY(commands);
    auto show = [&] {
      QTest::keyClick(app.win, Qt::Key_F10);
      QTRY_VERIFY(app.popupVisible("applicationMenu"));
    };
    auto *archive = app.item("appArchive");
    QVERIFY(archive);
    QCOMPARE(archive->property("action").value<QObject *>(),
             commands->property("archive").value<QObject *>());
    app.click("more");
    QTRY_VERIFY(app.item("moreApplicationMenu")->isVisible());
    app.click("moreApplicationMenu");
    QTRY_VERIFY(app.popupVisible("applicationMenu"));
    QVERIFY(!app.popupVisible("moreMenu"));
    const auto initial = app.ids();
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(app.ids(), initial);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    app.win->resize(640, 480);
    QTRY_VERIFY(app.win->property("narrow").toBool());
    QTRY_VERIFY(app.item("messageScroll")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.item("conversations")->hasActiveFocus());
    app.call("shortcuts");
    auto *scroll = app.item("shortcutScroll");
    QTRY_VERIFY(scroll->hasActiveFocus());
    auto *flick = scroll->property("contentItem").value<QQuickItem *>();
    QVERIFY(flick);
    QTest::keyClick(app.win, Qt::Key_PageDown);
    QTRY_VERIFY(flick->property("contentY").toReal() > 0);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    show();
    QTRY_VERIFY(app.item("appCompose")->hasActiveFocus());
    QTRY_VERIFY(app.item("appQuit")->mapToScene({0, 36}).y() <= 480);
    QCOMPARE(archive->height(), 36.0);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.item("draftBody")->isVisible());
    QTest::keyClick(app.win, Qt::Key_F10);
    QVERIFY(!app.popupVisible("applicationMenu"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    show();
    app.click("appArchive");
    QTRY_COMPARE(app.ids().size(), initial.size() - 1);
    app.call("navigate", "archive");
    show();
    QTRY_COMPARE(archive->property("text").toString(), QString("Move to inbox"));
    app.click("appArchive");
    app.call("navigate", "inbox");
    QTRY_COMPARE(app.ids(), initial);
    QSignalSpy quit(&app.engine, &QQmlEngine::quit);
    show();
    app.click("appQuit");
    QTRY_COMPARE(quit.count(), 1);
    QVERIFY(!plunder({"status"}));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void disconnectedApplicationMenu() {
    Desktop app;
    QVERIFY(app.open());
    QVERIFY(plunder({"shutdown"}));
    QTRY_VERIFY(app.win->property("disconnected").toBool());
    QTest::keyClick(app.win, Qt::Key_F10);
    QTRY_VERIFY(app.item("appPreferences")->hasActiveFocus());
    QVERIFY(!app.item("appArchive")->isEnabled());
    QVERIFY(!app.item("appCompose")->isEnabled());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void menuCloseLeavesServiceRunning() {
    const auto quits = QGuiApplication::quitOnLastWindowClosed();
    QGuiApplication::setQuitOnLastWindowClosed(false);
    const auto restore = qScopeGuard([&] { QGuiApplication::setQuitOnLastWindowClosed(quits); });
    Desktop app;
    QVERIFY(app.open());
    QTest::keyClick(app.win, Qt::Key_F10);
    QTRY_VERIFY(app.popupVisible("applicationMenu"));
    QTRY_VERIFY(app.item("appClose")->isEnabled());
    app.click("appClose");
    QTRY_VERIFY(!app.win->isVisible());
    QVERIFY(plunder({"status"}));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

#ifdef Q_OS_MACOS
#if QT_VERSION >= QT_VERSION_CHECK(6, 9, 0)
  void macUnifiedWindow() {
    if (QGuiApplication::platformName() != "cocoa")
      QSKIP("Requires AppKit and a window server");
    MailWindow chrome;
    Desktop app;
    app.mailWindow = &chrome;
    QVERIFY(app.open(true));
    auto *win = app.win;
    win->resize(1200, 760);
    QTRY_VERIFY(win->property("unified").toBool());
    QTRY_COMPARE(win->property("topPadding").toInt(), 0);
    QTRY_VERIFY(win->property("buttonClearance").toInt() > 0);
    const auto clearance = win->property("buttonClearance");
    QVERIFY(win->title().contains("Sample inbox"));
    auto *entry = win->findChild<QObject *>("native-window.sidebar");
    QVERIFY(entry && entry->property("enabled").toBool());
    QCOMPARE(entry->property("command").value<QObject *>(),
             app.item("dockToggle")->property("action").value<QObject *>());
    QVERIFY(invokeMacMenuItem("Hide Sidebar", {}));
    QTRY_VERIFY(app.item("listToggle")->isVisible());
    QTRY_VERIFY(app.item("listToggle")->mapToScene({}).x() >= clearance.toInt());
    app.click("listToggle");
    QTRY_VERIFY(app.item("dockToggle")->isVisible());
    win->showMinimized();
    QTRY_COMPARE(win->visibility(), QWindow::Minimized);
    win->showNormal();
    QTRY_VERIFY(win->isExposed());
    win->showFullScreen();
    QTRY_COMPARE(win->visibility(), QWindow::FullScreen);
    QTest::qWait(800); // Allow the native Space transition to settle.
    win->showNormal();
    QTRY_COMPARE(win->visibility(), QWindow::Windowed);
    QTRY_COMPARE(win->property("buttonClearance"), clearance);
    QTRY_COMPARE(win->property("topPadding").toInt(), 0);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }
#endif

  void macMenuBar() {
    HeldCheck held;
    if (QGuiApplication::platformName() != "cocoa")
      QSKIP("Run with the Cocoa platform plugin for native menus");
    Desktop app;
    QVERIFY(app.open(true));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
    QTRY_VERIFY(app.win->property("nativeMenus").toBool());
    auto entry = [&](const char *id) {
      return app.win->findChild<QObject *>(QString("native-") + id);
    };
    auto *compose = entry("draft.new");
    auto *archive = entry("message.archive");
    auto *quit = entry("application.quit");
    QVERIFY(compose && archive && quit);
    QVERIFY(invokeMacMenuItem("Select all on this page", "a"));
    QTRY_VERIFY(app.item("sampleSelectPage")->isVisible());
    app.call("back");
    QTRY_VERIFY(!app.item("sampleSelectPage")->isVisible());
    QCOMPARE(archive->property("command").value<QObject *>(),
             app.item("archive")->property("action").value<QObject *>());
    auto *updates = app.win->property("updates").value<QObject *>();
    QVERIFY(updates);
    updates->setProperty("backend", QVariant::fromValue(&held));
    QVERIFY(invokeMacMenuItem("Check for updates…", {}));
    QTRY_COMPARE(held.requests, 1);
    QTRY_VERIFY(app.item("checkUpdates")->hasActiveFocus());
    emit held.update_result(2, {});
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    QVERIFY(invokeMacMenuItem({}, ","));
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QVERIFY(!compose->property("enabled").toBool());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    QVERIFY(invokeMacMenuItem("New message", "n"));
    QTRY_VERIFY(app.item("draftBody")->isVisible());
    app.item("draftBody")->forceActiveFocus();
    QVERIFY(!archive->property("enabled").toBool());
    QVERIFY(!entry("mailbox.selectAll")->property("enabled").toBool());
    QVERIFY(!entry("conversation.open")->property("enabled").toBool());
    QVERIFY(!quit->property("enabled").toBool());
    QTest::keyClick(app.win, Qt::Key_J);
    QVERIFY(invokeMacMenuItem("Close window", "w"));
    QTRY_VERIFY(app.popupVisible("confirmDiscard"));
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.popupVisible("confirmDiscard"));
    QCOMPARE(app.item("draftBody")->property("text").toString(), QString("j"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.popupVisible("confirmDiscard"));
    app.click("discardDraft");
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QTRY_VERIFY(quit->property("enabled").toBool());
    QSignalSpy stopped(&app.engine, &QQmlEngine::quit);
    QVERIFY(invokeMacMenuItem({}, "q"));
    QTRY_COMPARE(stopped.count(), 1);
    QVERIFY(!plunder({"status"}));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

#endif

#ifdef Q_OS_MACOS
  void workspaceTriggers() {
    QTemporaryDir profile;
    AppLock lock(profile.path(), [](auto finish) { finish(true); });
    AutoLock policy(profile.path(), lock);
    watchDesktop(policy);
    policy.configure(true, 0, false, true);
    simulateWorkspaceChange(false);
    QVERIFY(!lock.locked());
    simulateWorkspaceChange(true);
    QTRY_VERIFY(lock.locked());
    lock.unlock();
    policy.configure(true, 0, true, false);
    simulateWorkspaceChange(true);
    QVERIFY(!lock.locked());
    simulateWorkspaceChange(false);
    QTRY_VERIFY(lock.locked());
  }
#endif

  void automaticTriggers() {
    QTemporaryDir profile;
    AppLock::Reply reply;
    AppLock lock(profile.path(), [&](auto finish) { reply = std::move(finish); });
    {
      AutoLock policy(profile.path(), lock);
      auto *timer = policy.findChild<QTimer *>();
      QVERIFY(timer && !timer->isActive());
      policy.desktopLocked();
      policy.sleeping(true);
      QVERIFY(!lock.locked());
      policy.configure(true, 0, true, false);
      QVERIFY(!timer->isActive());
      policy.sleeping(true);
      QVERIFY(!lock.locked());
      policy.desktopLocked();
      QVERIFY(lock.locked());
      lock.unlock();
      policy.desktopLocked();
      reply(true);
      QVERIFY(lock.locked());
      lock.unlock();
      reply(true);
      QVERIFY(!lock.locked());
      policy.configure(true, 0, false, true);
      policy.desktopLocked();
      policy.sleeping(false);
      QVERIFY(!lock.locked());
      policy.sleeping(true);
      QVERIFY(lock.locked());
      lock.unlock();
      reply(true);
      policy.configure(true, 0, false, false);
      QVERIFY(!policy.error().isEmpty());
      QVERIFY(policy.settings()["sleep"].toBool());
    }
    AutoLock restored(profile.path(), lock);
    QVERIFY(restored.settings()["enabled"].toBool());
    QVERIFY(!restored.settings()["desktop"].toBool());
    QCOMPARE(restored.settings()["minutes"].toInt(), 0);
    restored.sleeping(true);
    QVERIFY(lock.locked());
  }

  void messageDateStays() {
    Desktop app;
    QVERIFY(app.open());
    for (const int width : {1440, 1120, 900, 640}) {
      app.win->resize(width, 800);
      QTRY_COMPARE(app.win->contentItem()->width(), qreal(width));
      QTest::qWait(50);
      if (app.win->property("narrow").toBool())
        app.win->setProperty("reading", true);
      auto *date = app.item("messageDate");
      QTRY_VERIFY(date->isVisible());
      QVERIFY(!date->property("text").toString().isEmpty());
      QVERIFY(!date->property("truncated").toBool());
      QVERIFY(date->mapToScene({date->width(), 0}).x() <= width);
    }
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void privacyMask() {
    Desktop app;
    app.theme.setChoice("light");
    QVERIFY(app.open());
    auto toggle = [&] { QTest::keyClick(app.win, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier); };
    toggle();
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    if (const auto path = qEnvironmentVariable("PLUNDER_MASK_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(path));
    }
    // The layout stays: sidebar, a row per message and the open message. None
    // of its names, subjects or text are drawn.
    auto *cover = app.win->contentItem();
    auto *rows = visualChild(cover, "maskedRows");
    QVERIFY(rows);
    QCOMPARE(rows->property("count").toInt(), app.ids().size());
    QCOMPARE(app.item("maskedTitle")->property("text").toString(), QString("Unified inbox"));
    auto *surface = app.win->findChild<QObject *>("privacyMask")->property("contentItem").value<QQuickItem *>();
    QVERIFY(surface);
    QTRY_VERIFY(drawnText(surface).contains("Starred"));
    const auto drawn = drawnText(surface).join('\n');
    QVERIFY(drawn.contains("10:42") && drawn.contains("Work") && drawn.contains("Starred"));
    for (const auto *key : {"sender", "subject", "address"})
      QVERIFY2(!app.current(key).toString().isEmpty() && !drawn.contains(app.current(key).toString()), key);
    for (const auto *text : {"Daniel", "January", "proofs", "crop"})
      QVERIFY2(!drawn.contains(text), text);
    // It opens where the real list is scrolled to.
    app.click("revealMail");
    QTRY_VERIFY(!app.popupVisible("privacyMask"));
    auto *list = app.win->property("rowView").value<QQuickItem *>();
    QVERIFY(list);
    app.win->resize(1440, 600);
    QTRY_COMPARE(app.win->contentItem()->height(), 600.);
    list->setProperty("contentY", 200);
    const auto offset = list->property("contentY").toDouble() - list->property("originY").toDouble();
    QVERIFY(offset > 0);
    toggle();
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    rows = visualChild(cover, "maskedRows");
    QVERIFY(rows);
    QTRY_COMPARE(rows->property("contentY").toDouble() - rows->property("originY").toDouble(), offset);
    app.win->setProperty("screenSharing", true);
    QTRY_VERIFY(!app.item("revealMail")->isEnabled());
    app.win->setProperty("screenSharing", false);
    QVERIFY(app.popupVisible("privacyMask"));
    app.click("revealMail");
    QTRY_VERIFY(!app.popupVisible("privacyMask"));
    // Tabs are part of the layout too.
    QTest::keyClick(app.win, Qt::Key_T, Qt::ControlModifier);
    toggle();
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    QTRY_VERIFY(visualChild(cover, "maskedTabs"));
    app.win->setProperty("unified", true);
    app.win->setProperty("collapseSidebar", false);
    app.win->resize(960, 768);
    QTRY_COMPARE(visualChild(cover, "maskedTabs")->mapToScene({}).y(), 56);
    rows = visualChild(cover, "maskedRows");
    QVERIFY(rows);
    QTRY_COMPARE(rows->width(), 280);
    QTRY_COMPARE(rows->mapToScene({}), list->mapToScene({}));
    QCOMPARE(rows->mapToScene({}).y(), 100);
    if (const auto path = qEnvironmentVariable("PLUNDER_SAMPLE_CAPTURE"); !path.isEmpty())
      QVERIFY(app.win->grabWindow().save(path + "/masked-tabs.png"));
    toggle();
    QTRY_VERIFY(!app.popupVisible("privacyMask"));
    app.call("compose", false);
    auto *body = app.item("draftBody");
    body->setProperty("text", "Unsent");
    app.win->resize(640,480);
    toggle();
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QVERIFY(app.popupVisible("privacyMask"));
    toggle();
    QTRY_VERIFY(!app.popupVisible("privacyMask"));
    QCOMPARE(body->property("text").toString(), "Unsent");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void notificationPreferences() {
    Desktop app;
    QVERIFY(app.open());
    app.theme.setChoice("tokyo-night");
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    for (int i = 0; i < 6; ++i)
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(app.item("mailAlerts")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Tab);
    auto *details = app.item("notificationDetails");
    QTRY_VERIFY(details->hasActiveFocus());
    QVERIFY(details->property("checked").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(!app.providers.alerts()["details"].toBool());
    QTest::keyClick(app.win, Qt::Key_Tab);
    QTRY_VERIFY(app.item("quietHours")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Space);
    ProviderSetup restored(app.dir.path());
    QVERIFY(!restored.alerts()["details"].toBool());
    QVERIFY(restored.alerts()["quiet"].toBool());
    if (const auto path = qEnvironmentVariable("PLUNDER_ALERT_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(path));
    }
    app.win->resize(640, 480);
    app.item("mailAlerts")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.item("quietHours")->isEnabled());
    QVERIFY(!details->isEnabled());
    QCOMPARE(app.item("quietHours")->opacity(), 0.5);
    QVERIFY(!app.providers.alerts()["enabled"].toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void autoLockPreferences() {
    QTemporaryDir profile;
    AppLock lock(profile.path(), [](auto finish) { finish(true); });
    AutoLock policy(profile.path(), lock);
    Desktop app;
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa", nullptr, false, &lock, &policy));
    app.theme.setChoice("tokyo-night");
    app.win->resize(1100, 800);
    QTest::keyClick(app.win, Qt::Key_Comma, Qt::ControlModifier);
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    for (int i = 0; i < 4; ++i)
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    auto *master = app.item("automaticLock");
    QVERIFY(master);
    QTRY_VERIFY(master->hasActiveFocus());
    QVERIFY(!app.item("lockTimeout")->isEnabled());
    QCOMPARE(app.item("lockTimeout")->opacity(), 0.5);
    // Help text keeps its distance from the dividers.
    auto *setting = app.item("blockTrackingPixels")->parentItem();
    QTRY_VERIFY(setting->height() >= setting->implicitHeight() + 14);
    QTest::keyClick(app.win, Qt::Key_Space);
    auto *timer = policy.findChild<QTimer *>();
    QVERIFY(timer && timer->isActive());
    QCOMPARE(timer->interval(), 600000);
    if (const auto capture = qEnvironmentVariable("PLUNDER_AUTO_CAPTURE"); !capture.isEmpty()) {
      QTest::qWait(200);
      QVERIFY(app.win->grabWindow().save(capture));
    }
    auto previous = timer->timerId();
    QTest::keyClick(app.win, Qt::Key_Tab);
    QVERIFY(timer->timerId() != previous);
    QTRY_VERIFY(app.item("lockTimeout")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(timer->interval(), 900000);
    app.win->resize(640, 480);
    QTest::keyClick(app.win, Qt::Key_Tab);
    QTRY_VERIFY(app.item("lockDesktop")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Space);
    policy.desktopLocked();
    QVERIFY(!lock.locked());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    app.win->hide();
    timer->start(30);
    QTRY_VERIFY(lock.locked());
    QVERIFY(!app.win->findChild<QQuickWindow *>("lockWindow")->isVisible());
    QVERIFY(!timer->isActive());
    lock.unlock();
    QVERIFY(timer->isActive());
    QCOMPARE(timer->interval(), 900000);
    policy.configure(false, 15, false, true);
    QVERIFY(!timer->isActive());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void passwordLock() {
    QTemporaryDir profile;
    AppLock lock(profile.path(), nullptr, [](const QByteArray &input) {
      return input.size() == 2 && QThread::currentThread() != qApp->thread();
    });
    Desktop app;
    QVERIFY(app.open(false, nullptr, false, &lock));
    app.win->resize(640, 480);
    QTest::keyClick(app.win, Qt::Key_F10);
    QTRY_VERIFY(app.popupVisible("applicationMenu"));
    QTRY_VERIFY(app.item("appQuit")->mapToScene({0, 36}).y() <= 480);
    app.click("appLock");
    QTRY_VERIFY(lock.locked());
    auto *shield = app.win->findChild<QQuickWindow *>("lockWindow");
    QVERIFY(shield);
    auto *field = shield->findChild<QQuickItem *>("loginPassword");
    QVERIFY(field);
    QTRY_VERIFY(field->hasActiveFocus());
    QCOMPARE(field->width(), 300);
    QCOMPARE(field->height(), 36);
    QTest::keyClick(shield, Qt::Key_Return);
    QVERIFY(!lock.busy() && !lock.failed());
    QTest::keyClick(shield, Qt::Key_X);
    QCOMPARE(field->property("length").toInt(), 1);
    QVERIFY(field->property("displayText") != field->property("text"));
    QTest::keyClick(shield, Qt::Key_Return);
    QCOMPARE(field->property("length").toInt(), 0);
    QTRY_VERIFY(lock.failed());
    QVERIFY(lock.locked() && !app.win->isVisible());
    QTRY_VERIFY(field->hasActiveFocus());
    QTest::keyClick(shield, Qt::Key_Z, Qt::ControlModifier);
    QCOMPARE(field->property("length").toInt(), 0);
    QTest::keyClick(shield, Qt::Key_X);
    QVERIFY(shield->close());
    QCOMPARE(field->property("length").toInt(), 0);
    app.call("trayAction", "open");
    QTRY_VERIFY(field->hasActiveFocus());
    QTest::keyClick(shield, Qt::Key_Y);
    QTest::keyClick(shield, Qt::Key_Y);
    QTest::keyClick(shield, Qt::Key_Return);
    QTRY_VERIFY(!lock.locked());
    QVERIFY(app.win->isVisible() && !shield->isVisible());
    QCOMPARE(field->property("length").toInt(), 0);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void followUpPreferences() {
    Desktop app;
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    app.theme.setChoice("tokyo-night");
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    for (int i = 0; i < 5; ++i)
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    auto *master = app.item("pluginEnabled");
    QTRY_VERIFY(master && master->isVisible() && master->isEnabled());
    QTRY_COMPARE(master->width(), 44);
    QVERIFY(!master->property("checked").toBool());
    master->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("pluginReview"));
    QTRY_VERIFY(app.item("pluginCancel")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("pluginReview"));
    QVERIFY(!reminders()["enabled"].toBool());
    QVERIFY(app.popupVisible("preferencesSheet"));
    QTRY_VERIFY(master->mapToScene({0, 0}).x() > 1000);
    app.click("pluginEnabled");
    QTRY_VERIFY(app.popupVisible("pluginReview"));
    app.click("pluginConfirm");
    QTRY_VERIFY(master->property("checked").toBool());
    QTRY_VERIFY(app.item("followUp")->isVisible());
    auto *time = app.item("pluginTime");
    QTRY_COMPARE(time->width(), 380);
    if (const auto path = qEnvironmentVariable("PLUNDER_PLUGIN_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(250);
      QCOMPARE(app.win->size(), QSize(1100, 800));
      QVERIFY(app.win->grabWindow().save(path));
    }
    QCOMPARE(time->property("currentIndex").toInt(), 18);
    time->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Down);
    auto options = [&] {
      return app.win->property("pluginPrefs").value<QJSValue>().property("options");
    };
    QTRY_COMPARE(options().property("time").toString(), QString("09:30"));
    app.click("plugin-cancel");
    QTRY_VERIFY(!options().property("cancel").toBool());
    QVERIFY(plunder({"follow-ups", "remind", "work:1"}));
    QTRY_COMPARE(reminders()["active"].toInt(), 1);
    app.click("plugin-action");
    QTRY_VERIFY(!app.item("followUp")->isVisible());
    QCOMPARE(app.win->property("reminderView").toString(), QString("upcoming"));
    app.click("plugin-sidebar");
    QTRY_COMPARE(app.win->property("reminderView").toString(), QString());
    QCOMPARE(reminders()["active"].toInt(), 1);
    app.click("plugin-sidebar");
    QTRY_COMPARE(app.win->property("reminderView").toString(), QString("upcoming"));
    app.click("plugin-action");
    QTRY_VERIFY(app.item("followUp")->isVisible());
    app.click("pluginRemove");
    QTRY_VERIFY(app.popupVisible("pluginReview"));
    app.click("pluginConfirm");
    QTRY_COMPARE(reminders()["active"].toInt(-1), 0);
    QVERIFY(reminders()["enabled"].toBool());
    QTRY_VERIFY(master->isEnabled());
    app.click("pluginAccess");
    QTRY_VERIFY(app.popupVisible("pluginReview"));
    app.click("pluginConfirm");
    QTRY_VERIFY(!master->property("checked").toBool());
    QVERIFY(!reminders()["enabled"].toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void followUpSettingsAcrossWindows() {
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    Desktop other, app;
    QVERIFY(other.open());
    QVERIFY(app.open());
    app.win->resize(640, 480);
    app.call("navigate", "today");
    QTRY_VERIFY(app.item("agendaPreferences")->isVisible());
    QVERIFY(QMetaObject::invokeMethod(app.item("agendaPreferences"), "click"));
    QTRY_VERIFY(app.item("pluginEnabled")->isVisible());
    auto toggle = [&](const char *name) {
      auto *option = app.item(name);
      QTRY_VERIFY(option->isEnabled());
      option->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
    };
    toggle("plugin-sidebar");
    QTRY_VERIFY(!app.win->property("inAgenda").toBool());
    QTRY_VERIFY(!other.win->property("pluginPrefs").value<QJSValue>()
                     .property("options").property("sidebar").toBool());
    QVERIFY(other.item("followUp")->isVisible());
    toggle("plugin-action");
    QTRY_VERIFY(!other.item("followUp")->isVisible());
    toggle("plugin-action");
    QTRY_VERIFY(other.item("followUp")->isVisible());
    toggle("plugin-cancel");
    QTRY_VERIFY(!other.win->property("pluginPrefs").value<QJSValue>()
                     .property("options").property("cancel").toBool());
    QVERIFY(QMetaObject::invokeMethod(other.item("followUp"), "click"));
    QTRY_VERIFY(other.popupVisible("reminderPopover"));
    QVERIFY(!other.item("cancelOnReply")->property("checked").toBool());
    toggle("pluginEnabled");
    QTRY_VERIFY(app.popupVisible("pluginReview"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("pluginReview"));
    QVERIFY(reminders()["enabled"].toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
    QVERIFY2(other.errors.isEmpty(), qPrintable(other.errors.join('\n')));
  }

  void personalFollowUps() {
    Desktop app;
    QVERIFY(app.open());
    app.theme.setChoice("tokyo-night");
    app.win->resize(1100, 800);
    app.call("followUpPreferences");
    auto *account = app.item("pluginAccount");
    QTRY_VERIFY(account && account->isVisible());
    account->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(app.win->property("pluginAccount").toString(), QString("personal"));
    app.click("pluginEnabled");
    QTRY_VERIFY(app.popupVisible("pluginReview"));
    app.click("pluginConfirm");
    QTRY_VERIFY(app.item("pluginEnabled")->property("checked").toBool());
    QVERIFY(!reminders()["enabled"].toBool());
    app.click("plugin-cancel");
    QTRY_VERIFY(!app.win->property("configuring").toBool());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    QVERIFY(!app.item("followUp")->isVisible());
    app.call("navigate", "account:personal");
    QTRY_COMPARE(app.current("id").toInt(), 3);
    QTRY_VERIFY(app.item("followUp")->isVisible());
    app.click("followUp");
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    QVERIFY(!app.item("cancelOnReply")->property("checked").toBool());
    QTRY_VERIFY(app.item("remindTomorrow")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.win->property("reminderView").toString(), QString("upcoming"));
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    QVERIFY(plunder({"follow-ups", "remind", "work:3"}));
    QTRY_COMPARE(reminders()["active"].toInt(), 1);
    app.win->resize(1440, 1024);
    app.call("navigate", "upcoming");
    auto *additional = app.item("agendaAdditionalRows");
    QTRY_VERIFY(additional->isVisible() && additional->height() > 0);
    QTRY_COMPARE(additional->property("count").toInt(), 2);
    app.click("agendaAdditionalRows");
    QTRY_VERIFY(app.win->property("reminderToken").toString().startsWith("personal:"));
    if (const auto path = qEnvironmentVariable("PLUNDER_MULTI_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(250);
      QVERIFY(app.win->grabWindow().save(path));
    }
    app.item("agendaSearch")->setProperty("text", "Nora Ellis");
    QTRY_VERIFY(!additional->isVisible());
    QTRY_VERIFY(app.item("agendaOpen")->isVisible());
    app.click("agendaOpen");
    QTRY_VERIFY(!app.win->property("inAgenda").toBool());
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.current("id").toInt(), 3);
    app.call("navigate", "upcoming");
    app.item("agendaSearch")->setProperty("text", "Nora Ellis");
    QTRY_VERIFY(app.item("agendaComplete")->isVisible());
    app.click("agendaComplete");
    QTRY_VERIFY(!app.item("agendaOpen")->isVisible());
    QCOMPARE(reminders()["active"].toInt(), 1);
    app.call("navigate", "completed");
    QTRY_VERIFY(app.item("agendaOpen")->isVisible());
    app.click("agendaOpen");
    QTRY_COMPARE(app.current("accountId").toString(), QString("personal"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void agendaWindows() {
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    QVERIFY(plunder({"follow-ups", "remind", "work:1"}));
    Desktop first, second;
    QVERIFY(first.open());
    QVERIFY(second.open());
    for (auto *window : {&first, &second}) {
      QTRY_COMPARE(window->win->property("reminderView").toString(), QString("upcoming"));
      window->call("navigate", "upcoming");
      QTRY_VERIFY(window->item("agendaCheck")->isVisible());
    }
    second.item("agendaReschedule")->forceActiveFocus();
    QTest::keyClick(second.win, Qt::Key_Space);
    QTRY_VERIFY(second.popupVisible("agendaPicker"));
    QVERIFY(QMetaObject::invokeMethod(first.item("agendaCheck"), "click"));
    QTRY_VERIFY(!second.popupVisible("agendaPicker"));
    for (auto *window : {&first, &second}) {
      QTRY_COMPARE(window->win->property("reminderView").toString(), QString("completed"));
      QVERIFY(!window->item("agendaCheck")->isVisible());
      QVERIFY2(window->errors.isEmpty(), qPrintable(window->errors.join('\n')));
    }
  }

  void followUpAgenda() {
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    Desktop app;
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    app.theme.setChoice("tokyo-night");
    app.win->resize(1440, 1024);
    QTRY_VERIFY(app.item("followUp")->isVisible());
    app.item("followUp")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    QTest::keyClick(app.win, Qt::Key_Up);
    QTest::keyClick(app.win, Qt::Key_Return);
    auto bucket = [&] { return app.win->property("reminderView").toString(); };
    QTRY_COMPARE(bucket(), QString("today"));
    app.call("navigate", "today");
    auto *open = app.item("agendaOpen");
    QTRY_VERIFY(open && open->isVisible());
    QTRY_COMPARE(app.item("agendaTime")->property("text").toString(), QString("3:00 PM"));
    QTRY_VERIFY(open->mapToScene({0, 0}).x() > 1100);
    QCOMPARE(open->height(), 36);
    if (const auto path = qEnvironmentVariable("PLUNDER_AGENDA_CAPTURE"); !path.isEmpty()) {
      QTRY_VERIFY(!app.item("moveToast")->isVisible());
      QTest::qWait(250);
      QCOMPARE(app.win->size(), QSize(1440, 1024));
      QVERIFY(app.win->grabWindow().save(path));
    }
    app.click("agendaSearch");
    QTRY_VERIFY(app.item("agendaSearch")->hasActiveFocus());
    app.item("agendaSearch")->setProperty("text", "no match");
    QTRY_VERIFY(!open->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(open->isVisible());
    app.click("agendaOpen");
    QTRY_VERIFY(!app.win->property("inAgenda").toBool());
    QCOMPARE(app.current("id").toInt(), 1);
    app.call("navigate", "today");
    app.click("agendaReschedule");
    QTRY_VERIFY(app.popupVisible("agendaPicker"));
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(bucket(), QString("upcoming"));
    QTRY_VERIFY(!open->isVisible());
    app.win->resize(1024, 768);
    QTRY_VERIFY(app.item("agendaDrawer")->isVisible());
    app.click("agendaDrawer");
    auto focused = [&] {
      return app.win->activeFocusItem() ? app.win->activeFocusItem()->objectName() : QString();
    };
    QTRY_COMPARE(focused(), QString("nav-today"));
    QTest::keyClick(app.win, Qt::Key_Down);
    QCOMPARE(focused(), QString("nav-upcoming"));
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QTRY_VERIFY(open->isVisible());
    app.click("agendaComplete");
    QTRY_COMPARE(bucket(), QString("completed"));
    QTRY_COMPARE(reminders()["completed"].toInt(), 1);
    app.call("navigate", "completed");
    app.win->resize(640, 480);
    QTRY_VERIFY(open->isVisible());
    QVERIFY(!app.item("agendaComplete")->isVisible());
    QVERIFY(plunder({"follow-ups", "disable", "work"}));
    QTRY_VERIFY(!app.win->property("inAgenda").toBool());
    QVERIFY(!open->isVisible());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void reminderPreset() {
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    Desktop app;
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    app.win->resize(900, 640);
    auto *button = app.item("followUp");
    QTRY_VERIFY(button && button->isVisible() && button->property("iconOnly").toBool());
    button->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    auto *tomorrow = app.item("remindTomorrow");
    QTRY_VERIFY(tomorrow->hasActiveFocus());
    QVERIFY(tomorrow->mapToScene({0, 0}).x() >= 0);
    QVERIFY(tomorrow->mapToScene({tomorrow->width(), 0}).x() <= app.win->width());
    QTest::keyClick(app.win, Qt::Key_Down);
    QVERIFY(!tomorrow->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Up);
    QVERIFY(tomorrow->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(!app.popupVisible("reminderPopover"));
    QTRY_COMPARE(reminders()["active"].toInt(), 1);
    QVERIFY(plunder({"receive-sample"}));
    QTRY_COMPARE(reminders()["completed"].toInt(), 1);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void reminderPopover() {
    Desktop app;
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    app.theme.setChoice("tokyo-night");
    app.win->resize(1440, 1024);
    auto *button = app.item("followUp");
    QVERIFY(button);
    QVERIFY(!button->isVisible());
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    QTRY_VERIFY(button->isVisible());
    app.click("followUp");
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    QTRY_VERIFY(app.item("remindTomorrow")->hasActiveFocus());
    if (const auto path = qEnvironmentVariable("PLUNDER_REMINDER_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(250);
      QCOMPARE(app.win->size(), QSize(1440, 1024));
      QVERIFY(app.win->grabWindow().save(path));
    }
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("reminderPopover"));
    app.click("followUp");
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    app.click("cancelOnReply");
    QVERIFY(!app.item("cancelOnReply")->property("checked").toBool());
    app.click("chooseReminder");
    QTRY_VERIFY(app.item("reminderTime")->isVisible());
    auto *day = app.item("reminderDay");
    day->setProperty("currentIndex", 27);
    QVERIFY(!app.item("saveReminder")->isEnabled());
    day->setProperty("currentIndex", 28);
    QVERIFY(app.item("saveReminder")->isEnabled());
    app.item("reminderTime")->setProperty("text", "25:00");
    QVERIFY(!app.item("saveReminder")->isEnabled());
    app.item("reminderTime")->setProperty("text", "14:15");
    QVERIFY(app.item("saveReminder")->isEnabled());
    app.click("saveReminder");
    QTRY_VERIFY(!app.popupVisible("reminderPopover"));
    QTRY_COMPARE(reminders()["active"].toInt(), 1);
    QVERIFY(plunder({"receive-sample"}));
    QTRY_COMPARE(reminders()["delivered"].toInt(), 1);
    QCOMPARE(reminders()["active"].toInt(), 1);
    app.click("followUp");
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    QVERIFY(plunder({"follow-ups", "disable", "work"}));
    QTRY_VERIFY(!button->isVisible());
    QTRY_VERIFY(!app.popupVisible("reminderPopover"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void manualLock() {
    AppLock::Reply reply;
    int attempts = 0;
    QTemporaryDir profile;
    AppLock lock(profile.path(), [&](auto callback) {
      ++attempts;
      reply = std::move(callback);
    });
    Desktop app;
    const bool cocoa = QGuiApplication::platformName() == "cocoa";
    QVERIFY(app.open(cocoa, nullptr, false, &lock));
    app.theme.setChoice("tokyo-night");
    StatusTray tray(app.win, app.theme);
    auto action = [&](const char *name) {
      return tray.menu().findChild<QAction *>(name);
    };
    action("compose")->trigger();
    auto *body = app.item("draftBody");
    QVERIFY(body);
    QTRY_VERIFY(body->isVisible());
    body->setProperty("text", "Draft for later");
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    QVERIFY(plunder({"follow-ups", "remind", "work:1"}));
    QTRY_COMPARE(reminders()["active"].toInt(), 1);
    const auto before = app.ids().size();
    QVERIFY(action("lock")->isVisible());
    action("lock")->trigger();
    QVERIFY(lock.locked());
    auto *shield = app.win->findChild<QQuickWindow *>("lockWindow");
    QVERIFY(shield);
    QVERIFY(QTest::qWaitForWindowExposed(shield));
    QVERIFY(!app.win->isVisible());
    QVERIFY(!action("unread")->isVisible());
    QVERIFY(action("unread")->text().isEmpty());
    QVERIFY(!action("compose")->isEnabled());
    QVERIFY(!action("quit")->isEnabled());
    QVERIFY(!app.win->property("loaded").toBool());
    auto *button = shield->findChild<QQuickItem *>("unlockButton");
    QVERIFY(button);
    QTRY_VERIFY(button->hasActiveFocus());
    QCOMPARE(button->width(), 300);
    QCOMPARE(button->height(), 36);
    if (const auto capture = qEnvironmentVariable("PLUNDER_LOCK_CAPTURE"); !capture.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(shield->grabWindow().save(capture));
    }
    shield->resize(640, 480);
    QTest::keyClick(shield, Qt::Key_Escape);
    tray.open();
    app.call("trayAction", "search");
    QVERIFY(!app.win->isVisible());
    QVERIFY(!shield->close());
    QVERIFY(plunder({"receive-sample"}));
    QVERIFY(plunder({"receive-sample"}));
    QTRY_COMPARE(reminders()["completed"].toInt(), 1);
    QCOMPARE(reminders()["delivered"].toInt(), 1);
    QCOMPARE(reminders()["pending"].toInt(-1), 0);
    QVERIFY(lock.locked() && !app.win->isVisible());
    QTRY_COMPARE(app.ids().size(), before + 1);
    QVERIFY(action("unread")->text().isEmpty());
    QTest::keyClick(shield, Qt::Key_Return);
    QVERIFY(lock.busy());
    lock.unlock();
    QCOMPARE(attempts, 1);
    reply(false);
    QVERIFY(lock.failed());
    QVERIFY(!app.win->isVisible());
    QTRY_VERIFY(button->hasActiveFocus());
    QTest::keyClick(shield, Qt::Key_Space);
    QCOMPARE(attempts, 2);
    reply(true);
    QTRY_VERIFY(app.win->isVisible() && !shield->isVisible());
    QTRY_VERIFY(action("unread")->text().startsWith("9 unread"));
    QVERIFY(body->isVisible());
    QCOMPARE(body->property("text").toString(), "Draft for later");
#ifdef Q_OS_MACOS
    if (cocoa) {
      QVERIFY(invokeMacMenuItem("Lock Plunder", "l"));
      QTRY_VERIFY(lock.locked());
      QVERIFY(!app.win->isVisible());
      QVERIFY(!invokeMacMenuItem("New message", "n"));
    }
#endif
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void otherWindowLocks() {
    QTemporaryDir profile;
    AppLock other(profile.path(), [](auto callback) { callback(true); });
    AppLock first(profile.path(), [](auto callback) { callback(true); });
    QVERIFY(first.lock());
    QTRY_VERIFY(other.locked());
    first.unlock();
    QVERIFY(!first.locked());
    QVERIFY(other.locked());
    other.unlock();
    QVERIFY(!other.locked());
  }

  void lockedLaunch() {
    QTemporaryDir profile;
    AppLock::Reply reply;
    auto auth = [&](auto callback) { reply = std::move(callback); };
    {
      AppLock first(profile.path(), auth);
      Desktop app;
      QVERIFY(app.open(false, nullptr, false, &first));
      QTest::keyClick(app.win, Qt::Key_L, Qt::ControlModifier | Qt::ShiftModifier);
      QTRY_VERIFY(first.locked());
    }
    AppLock lock(profile.path(), auth);
    QVERIFY(lock.locked());
    Desktop app;
    QVERIFY(app.open(false, nullptr, true, &lock));
    auto *shield = app.win->findChild<QQuickWindow *>("lockWindow");
    QVERIFY(shield);
    QVERIFY(!shield->isVisible());
    StatusTray tray(app.win, app.theme);
    if (QGuiApplication::platformName() == "cocoa")
      QVERIFY(tray.publish());
    tray.open();
    QTRY_VERIFY(shield->isVisible());
    QVERIFY(!app.win->isVisible());
    QVERIFY(app.win->property("requestedContent").toString().isEmpty());
    lock.unlock();
    reply(true);
    AppLock reopened(profile.path(), auth);
    QVERIFY(!reopened.locked());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void loginBackground() {
    Desktop app;
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa", nullptr, true));
    QVERIFY(!app.win->isVisible());
    QVERIFY(app.win->property("requestedContent").toString().isEmpty());
    StatusTray tray(app.win, app.theme);
    tray.open();
    QTRY_VERIFY(app.win->isVisible());
    QTRY_VERIFY(app.win->property("loaded").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void loginEntries() {
    for (auto format : {LoginStartup::LaunchAgent, LoginStartup::DesktopEntry}) {
      QTemporaryDir dir;
      QVERIFY(dir.isValid());
      const QString exe = "/Applications/Mail & 100% $test/Plunder";
      LoginStartup startup(format, exe, dir.path());
      QVERIFY(startup.enabled());
      QFile entry(dir.filePath(format == LoginStartup::LaunchAgent
                                   ? "LaunchAgents/com.iwonderdesigns.plunder.login.plist"
                                   : "autostart/com.iwonderdesigns.plunder.login.desktop"));
      QVERIFY(entry.open(QIODevice::ReadOnly));
      const auto data = entry.readAll();
      entry.close();
      QVERIFY(data.contains("--background"));
      if (format == LoginStartup::LaunchAgent) {
        QVERIFY(data.contains("Mail &amp; 100% $test"));
#ifdef Q_OS_MACOS
        QCOMPARE(QProcess::execute("/usr/bin/plutil", {"-lint", entry.fileName()}), 0);
#endif
      } else {
        QVERIFY(data.contains(R"(Exec="/Applications/Mail & 100%% \\$test/Plunder" --background)"));
      }
      startup.setEnabled(false);
      QVERIFY(!entry.exists());
      LoginStartup reopened(format, exe, dir.path());
      QVERIFY(!reopened.enabled());
      reopened.setEnabled(true);
      QVERIFY(entry.remove());
      LoginStartup removed(format, exe, dir.path());
      QVERIFY(!removed.enabled());
      QVERIFY(entry.open(QIODevice::WriteOnly));
      entry.write("Hidden=true");
      entry.close();
      removed.setEnabled(true);
      QVERIFY(!removed.available());
      QVERIFY(entry.open(QIODevice::ReadOnly));
      QCOMPARE(entry.readAll(), "Hidden=true");
    }
  }

  void loginEntryKeepsItsChoiceUnderTheNewName() {
    for (auto format : {LoginStartup::LaunchAgent, LoginStartup::DesktopEntry}) {
      QTemporaryDir dir;
      const bool agent = format == LoginStartup::LaunchAgent;
      const auto file = [&](const QString &name) {
        return dir.filePath(agent ? "LaunchAgents/" + name + ".plist" : "autostart/" + name + ".desktop");
      };
      const auto now = file("com.iwonderdesigns.plunder.login"), old = file("org.plunder.preview");
      const auto read = [](const QString &path) {
        QFile entry(path);
        return entry.open(QIODevice::ReadOnly) ? entry.readAll() : QByteArray();
      };
      const auto write = [](const QString &path, const QByteArray &data) {
        QFile entry(path);
        return entry.open(QIODevice::WriteOnly) && entry.write(data) == data.size();
      };
      const QString exe = "/Applications/Plunder";
      QVERIFY(LoginStartup(format, exe, dir.path()).enabled());
      const auto contents = read(now);
      auto previous = contents;
      previous.replace("com.iwonderdesigns.plunder.login", "org.plunder.preview");
      QVERIFY(QFile::remove(now) && write(old, previous));
      LoginStartup moved(format, exe, dir.path());
      QVERIFY(moved.enabled() && moved.available());
      QCOMPARE(read(now), contents);
      QVERIFY(!QFile::exists(old));
      // Turned off stays off, and an edited old entry is left alone.
      moved.setEnabled(false);
      QVERIFY(!LoginStartup(format, exe, dir.path()).enabled());
      QVERIFY(write(old, previous + "# mine"));
      LoginStartup edited(format, exe, dir.path());
      QVERIFY(!edited.enabled() && !edited.available());
      QCOMPARE(read(old), previous + "# mine");
      QVERIFY(!QFile::exists(now));
    }
  }

  void releaseCheck() {
    HeldCheck held;
    Desktop app;
    QVERIFY(app.open());
    auto *updates = app.win->property("updates").value<QObject *>();
    QVERIFY(updates);
    updates->setProperty("backend", QVariant::fromValue(&held));
    app.win->resize(640, 480);
    QTest::keyClick(app.win, Qt::Key_F10);
    QTRY_VERIFY(app.popupVisible("applicationMenu"));
    app.click("appUpdates");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    auto *button = app.item("checkUpdates");
    QVERIFY(button);
    QTRY_VERIFY(button->hasActiveFocus());
    QCOMPARE(button->height(), 36);
    auto visibleCheck = [&] {
      return button->mapToScene(QPointF(0, 0)).y() >= 56 &&
             button->mapToScene(QPointF(0, button->height())).y() <= app.win->height();
    };
    QTRY_VERIFY(visibleCheck());
    // Reflow from two columns to stacked settings with the request still held.
    app.win->resize(1100, 800);
    QTRY_VERIFY(visibleCheck() && button->mapToScene(QPointF()).x() > 640);
    app.win->resize(640, 480);
    QTRY_VERIFY(visibleCheck() && button->mapToScene(QPointF()).x() < 640);
    QVERIFY(button->hasActiveFocus());
    QCOMPARE(held.requests, 1);
    QVERIFY(updates->property("busy").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    auto *automatic = app.item("automaticUpdates");
    automatic->forceActiveFocus();
    for (bool enabled : {true, false}) {
      QTest::keyClick(app.win, Qt::Key_Space);
      QCOMPARE(updates->property("automatic").toBool(), enabled);
      QCOMPARE(ProfileSettings::read(app.dir.path())["updates"].toObject()["automatic"], QJsonValue(enabled));
    }
    QCOMPARE(held.requests, 1);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    const auto before = app.ids();
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_VERIFY(app.ids().size() == before.size() - 1);
    const auto after = app.ids();
    emit held.update_result(2, {});
    QTRY_VERIFY(updates->property("failed").toBool());
    QCOMPARE(app.ids(), after);
    QVERIFY(!app.popupVisible("preferencesSheet"));
    app.call("checkUpdates");
    QTRY_COMPARE(held.requests, 2);
    emit held.update_result(2, R"({"installed":"0.4.0","latest":"0.5.0","available":true,"checked":1234})");
    QTRY_VERIFY(updates->property("summary").toString().contains("0.5.0"));
    QVERIFY(!updates->property("failed").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void loginStartup() {
    Desktop app;
    LoginStartup login(LoginStartup::DesktopEntry, "/bin/plunder", app.dir.path());
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa", &login));
    app.theme.setChoice("tokyo-night");
    app.win->resize(1100, 800);
    QTest::keyClick(app.win, Qt::Key_Comma, Qt::ControlModifier);
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    for (int i = 0; i < 3; ++i)
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    auto *toggle = app.item("loginStartup");
    QVERIFY(toggle);
    QTRY_VERIFY(toggle->hasActiveFocus());
    QVERIFY(toggle->property("checked").toBool());
    if (const auto capture = qEnvironmentVariable("PLUNDER_LOGIN_CAPTURE"); !capture.isEmpty()) {
      QTest::qWait(250);
      QVERIFY(app.win->grabWindow().save(capture));
    }
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(!login.enabled());
    QVERIFY(!toggle->property("checked").toBool());
    app.win->resize(640, 480);
    QTRY_VERIFY(toggle->width() <= toggle->parentItem()->width());
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(login.enabled());
    QVERIFY(toggle->property("checked").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(QDir(app.dir.path()).rmdir("autostart"));
    QFile blocker(app.dir.filePath("autostart"));
    QVERIFY(blocker.open(QIODevice::WriteOnly));
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(!login.enabled());
    QVERIFY(!toggle->property("checked").toBool());
    QVERIFY(!login.help().isEmpty());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void notificationActivation() {
    Desktop app;
    AppLock lock(app.dir.path(), [](auto callback) { callback(true); });
    QVERIFY(lock.lock());
    QVERIFY(app.open(false, nullptr, true, &lock));
    app.win->resize(800, 1000);
    const QVariantMap target{{"accountId", "personal"}, {"id", 3}};
    app.call("activateMail", QVariantMap{{"sample", target}});
    auto *shield = app.win->findChild<QQuickWindow *>("lockWindow");
    QTRY_VERIFY(shield && shield->isVisible());
    QVERIFY(!app.win->isVisible());
    QVERIFY(app.win->property("requestedContent").toString().isEmpty());
    lock.unlock();
    QTRY_VERIFY(app.win->isVisible());
    QTRY_COMPARE(app.current("accountId").toString(), QString("personal"));
    QTRY_COMPARE(app.current("id").toInt(), 3);
    QTRY_VERIFY(app.win->property("reading").toBool());
    QFile savedTab(app.settingsPath);
    QVERIFY(savedTab.open(QIODevice::ReadOnly));
    QVERIFY(savedTab.readAll().contains("account:personal"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.win->property("reading").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void notificationDuringSync() {
    Desktop app;
    QVERIFY(QFile(app.dir.filePath("readonly.sqlite")).open(QIODevice::WriteOnly));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
  status)
    echo '{"account":"a","generation":"v1","status":"connected"}'
    echo '{"account":"b","generation":"v2","status":"connected"}' ;;
  browse)
    input=$(cat)
    a='{"account":"a","generation":"v1","id":"same","sender":"Ada","subject":"First","received":1798479001}'
    b='{"account":"b","generation":"v2","id":"same","sender":"Maya","subject":"Second","received":1798479000}'
    case "$input" in
      *'"folder":"notification"'*'"generation":"old"'*) rows=; count=0 ;;
      *'"folder":"notification"'*'"targets":'*'"v1"'*'"v2"'*) rows="$a,$b"; count=2 ;;
      *'"folder":"notification"'*'"targets":'*'"v2"'*) rows="$b"; count=1 ;;
      *) rows="$a"; count=1 ;;
    esac
    echo '{"account":"*","status":"local","offset":0,"total":'"$count"',"headers":['"$rows"']}' ;;
  desktop-read)
    test "$3" = b
    cat > read-request
    while test ! -e release; do sleep 0.02; done
    echo '{"text":"Second issue"}' ;;
  *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open());
    app.win->resize(800, 1000);
    auto *live = app.win->property("connectedMail").value<QObject *>();
    auto *list = app.item("liveList");
    QTRY_VERIFY(list && list->hasActiveFocus());
    const QVariantMap first{{"id", "same"}, {"account", "a"}, {"generation", "v1"}};
    const QVariantMap second{{"id", "same"}, {"account", "b"}, {"generation", "v2"}};
    auto activate = [&](QVariantList targets) {
      app.call("activateMail", QVariantMap{{"messages", targets}});
    };
    app.providers.serviceProgress(true, 12, false, false);
    activate({second});
    QTRY_COMPARE(live->property("openedAccount").toString(), QString("b"));
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("read-request")));
    QVERIFY(!list->isVisible());
    // A second click can replace the pending download without waiting for sync.
    activate({first, second});
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QTRY_VERIFY(list->isVisible() && list->hasActiveFocus());
    QVERIFY(live->property("openedId").toString().isEmpty());
    QVERIFY(app.providers.syncing());
    QVERIFY(QFile(app.dir.filePath("release")).open(QIODevice::WriteOnly));
    QTest::keyClick(app.win, Qt::Key_Down);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(live->property("body").toString(), QString("Second issue"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus());
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    app.providers.serviceProgress(false, 12, false, false);
    // The other account was removed after a grouped alert was posted.
    app.call("activateMail", QVariantMap{{"messages", QVariantList{second}}, {"batch", true}});
    QTRY_VERIFY(!app.providers.foregroundBusy() && list->property("count").toInt() == 1);
    QVERIFY(list->isVisible() && live->property("openedId").toString().isEmpty());
    auto stale = second;
    stale["generation"] = "old";
    activate({stale});
    QTRY_VERIFY(!app.providers.foregroundBusy() && !list->property("count").toInt());
    QVERIFY(live->property("openedId").toString().isEmpty());
    app.call("activateMail", QVariantMap{{"followUps", true}});
    QTRY_COMPARE(live->property("folder").toString(), QString("follow-ups"));
    QTRY_VERIFY(!app.providers.foregroundBusy() && list->property("count").toInt() == 1);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void statusTray() {
    const auto quits = QGuiApplication::quitOnLastWindowClosed();
    const auto restore = qScopeGuard([quits] {
      QGuiApplication::setQuitOnLastWindowClosed(quits);
    });
    QGuiApplication::setQuitOnLastWindowClosed(false);
    Desktop app;
    const bool cocoa = QGuiApplication::platformName() == "cocoa";
    AppLock lock(app.dir.path(), [](auto callback) { callback(false); });
    QVERIFY(app.open(cocoa, nullptr, false, cocoa ? &lock : nullptr));
    StatusTray tray(app.win, app.theme);
    const auto address = app.dir.filePath("tray");
    TrayLaunch owner(address);
    QCOMPARE(owner.start(), TrayLaunch::Owner);
    TrayLaunch background(address);
    QSignalSpy requests(&owner, &TrayLaunch::requested);
    QCOMPARE(background.start(false), TrayLaunch::Forwarded);
    QCoreApplication::processEvents();
    QCOMPARE(requests.count(), 0);
    connect(&owner, &TrayLaunch::requested, &tray, &StatusTray::open);
    auto item = [&](const char *name) {
      return tray.menu().findChild<QAction *>(name);
    };
    for (auto name : {"unread", "status", "open", "compose", "search",
                      "preferences", "quit"})
      QVERIFY(item(name));
    if (cocoa)
      QVERIFY(tray.publish());
    else if (!QSystemTrayIcon::isSystemTrayAvailable())
      QVERIFY(!tray.publish());
    QTRY_COMPARE(item("unread")->text(), QString("8 unread · Work 4 · Personal 4"));
    QCOMPARE(item("status")->text(), QString("Sample mailbox connected"));
    const auto output = qEnvironmentVariable("PLUNDER_TRAY_CAPTURE");
    if (!output.isEmpty()) {
      tray.menu().adjustSize();
      QVERIFY(tray.menu().grab().save(QDir(output).filePath("menu.png")));
    }
    QTRY_VERIFY(app.win->property("loaded").toBool());
    QVERIFY(app.win->close());
    QTRY_VERIFY(!app.win->isVisible());
    QVERIFY(!app.win->property("loaded").toBool());
    QVERIFY(plunder({"receive-sample"}));
    QTRY_COMPARE(item("unread")->text(), QString("9 unread · Work 5 · Personal 4"));
    QVERIFY(plunder({"receive-sample"}));
    QVERIFY(plunder({"read", "work:16"}));
    QTRY_COMPARE(item("unread")->text(), QString("8 unread · Work 4 · Personal 4"));
    QVERIFY(app.win->property("requestedContent").toString().isEmpty());
    QVERIFY(!app.win->property("loaded").toBool());
    TrayLaunch second(address);
    QCOMPARE(second.start(), TrayLaunch::Forwarded);
    QTRY_VERIFY(app.win->isVisible());
    QTRY_VERIFY(app.win->property("loaded").toBool());
    app.call("navigate", "archive");
    item("unread")->trigger();
    QTRY_COMPARE(app.win->property("view").toString(), QString("inbox"));
    QVERIFY(app.win->close());
    item("compose")->trigger();
    QTRY_VERIFY(app.win->isVisible() && app.item("draftBody")->isVisible());
    QVERIFY(!item("quit")->isEnabled());
    QVERIFY(!item("compose")->isEnabled());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(item("search")->isEnabled());
    item("search")->trigger();
    QTRY_VERIFY(app.item("searchText")->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(item("preferences")->isEnabled());
    item("preferences")->trigger();
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    QVERIFY(app.win->close());
    QVERIFY(plunder({"shutdown"}));
    QTRY_COMPARE(item("status")->text(), QString("Service disconnected"));
    QVERIFY(!item("unread")->isVisible());
    QVERIFY(!item("compose")->isEnabled());
    item("open")->trigger();
    QTRY_VERIFY(app.win->isVisible() && app.win->property("ready").toBool());
    QTRY_VERIFY(item("unread")->isVisible());
    QSignalSpy quit(&app.engine, &QQmlEngine::quit);
    item("quit")->trigger();
    QTRY_COMPARE(quit.count(), 1);
    QTRY_VERIFY(!plunder({"status"}));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void deliveryWhileClosed() {
    const bool cocoa = QGuiApplication::platformName() == "cocoa";
    const auto quits = QGuiApplication::quitOnLastWindowClosed();
    const auto restore = qScopeGuard([quits] {
      QGuiApplication::setQuitOnLastWindowClosed(quits);
    });
    QGuiApplication::setQuitOnLastWindowClosed(false);
    auto status = [] {
      QProcess cli;
      cli.start(QCoreApplication::applicationDirPath() + "/plunder",
                {"--json", "status"});
      if (!cli.waitForFinished(5000) || cli.exitCode() != 0)
        return QJsonObject{};
      return QJsonDocument::fromJson(cli.readAllStandardOutput()).object();
    };
    const auto initial = status();
    const int pid = initial["pid"].toInt();
    QVERIFY(pid > 0);
    QCOMPARE(initial["unread"].toInt(), 8);
    {
      Desktop first;
      QVERIFY(first.open(cocoa));
      QTRY_COMPARE(status()["subscribers"].toInt(-1), 1);
      QVERIFY(plunder({"archive", "1"}));
      QTRY_COMPARE(first.current("id").toInt(), 2);
#ifdef Q_OS_MACOS
      if (cocoa)
        QVERIFY(invokeMacMenuItem("Close window", "w"));
      else
#endif
        QTest::keyClick(first.win, Qt::Key_W, Qt::ControlModifier);
      QTRY_VERIFY(!first.win->isVisible());
      QVERIFY2(first.errors.isEmpty(), qPrintable(first.errors.join('\n')));
    }
    // Wait for the service to observe release of the first subscription.
    QTRY_COMPARE(status()["subscribers"].toInt(-1), 0);
    const auto closed = status();
    QCOMPARE(closed["pid"].toInt(), pid);
    QCOMPARE(closed["unread"].toInt(), 7);
    QVERIFY(plunder({"receive-sample"}));
    QVERIFY(plunder({"receive-sample"}));
    const auto delivered = status();
    QCOMPARE(delivered["revision"].toInt(), closed["revision"].toInt() + 1);
    QCOMPARE(delivered["unread"].toInt(), 8);
    QCOMPARE(delivered["subscribers"].toInt(-1), 0);

    Desktop next;
    QVERIFY(next.open(cocoa));
    QTRY_COMPARE(status()["subscribers"].toInt(-1), 1);
    QCOMPARE(status()["pid"].toInt(), pid);
    QCOMPARE(next.current("accountId").toString(), QString("work"));
    QCOMPARE(next.current("id").toInt(), 16);
    QTRY_VERIFY(next.current("body").toString().contains("wider crop"));
    QCOMPARE(next.ids().count("16"), 1);
    QVERIFY(!next.ids().contains("1"));
    QVERIFY(plunder({"read", "work:16"}));
    QTRY_VERIFY(!next.current("unread").toBool());
    QVERIFY(plunder({"receive-sample"}));
    QCOMPARE(status()["unread"].toInt(), 7);
    QCOMPARE(status()["revision"].toInt(), delivered["revision"].toInt() + 1);
    QSignalSpy quit(&next.engine, &QQmlEngine::quit);
#ifdef Q_OS_MACOS
    if (cocoa)
      QVERIFY(invokeMacMenuItem({}, "q"));
    else
#endif
      QTest::keyClick(next.win, Qt::Key_Q, Qt::ControlModifier);
#ifdef Q_OS_LINUX
    QTRY_VERIFY(next.item("keepRunning")->hasActiveFocus());
    next.click("confirmQuit");
#endif
    QTRY_COMPARE(quit.count(), 1);
    QTRY_VERIFY(!plunder({"status"}));
    QVERIFY2(next.errors.isEmpty(), qPrintable(next.errors.join('\n')));
  }

  void aboutServerRestart() {
    // An older server holds the retirement reply until the test releases it.
    // Only the replacement is the actual adjacent disposable plunderd.
    QTemporaryDir profile;
    QVERIFY(profile.isValid());
    const auto previous = qgetenv("PLUNDER_RUNTIME_DIR");
    qputenv("PLUNDER_RUNTIME_DIR", profile.path().toUtf8());
    const auto restore = qScopeGuard([&] { qputenv("PLUNDER_RUNTIME_DIR", previous); });
    QVERIFY(QFile(profile.filePath("mail-v5.lock")).open(QIODevice::WriteOnly));
    QLocalServer old;
    QVERIFY(old.listen(profile.filePath("mail-v5.sock")));
    const auto cleanup = qScopeGuard([&] {
      if (!old.isListening()) plunder({"shutdown"});
    });
    QPointer<QLocalSocket> held;
    QPointer<QLocalSocket> watch;
    int attempts = 0;
    bool initial = true;
    auto reply = [](QLocalSocket *socket, QJsonObject value) {
      const auto bytes = QJsonDocument(QJsonObject{{"Ok", value}}).toJson(QJsonDocument::Compact);
      QDataStream stream(socket);
      stream << quint32(bytes.size());
      socket->write(bytes);
    };
    connect(&old, &QLocalServer::newConnection, &old, [&] {
      auto *socket = old.nextPendingConnection();
      connect(socket, &QLocalSocket::readyRead, socket, [&, socket] {
        QDataStream stream(socket);
        stream.startTransaction();
        QByteArray bytes;
        stream >> bytes;
        if (!stream.commitTransaction()) return;
        const auto operation = QJsonDocument::fromJson(bytes).object().value("operation");
        if (operation == "status") {
          reply(socket, {{"pid", 123}, {"version", 5}, {"appVersion", "0.1.0"},
                         {"replaceable", true}, {"subscribers", initial ? 1 : 0}});
          initial = false;
        } else if (operation.toObject().contains("watch")) {
          watch = socket;
          reply(socket, {{"revision", 1}, {"backgroundMail", QJsonObject{{"run", 1}, {"running", true}}}});
        } else if (operation.toObject().contains("page")) {
          reply(socket, {{"revision", 1}, {"messages", QJsonArray{}}, {"accounts", QJsonArray{}}});
        } else if (operation.toObject().contains("retire")) {
          QCOMPARE(operation.toObject()["retire"].toObject()["pid"].toInt(), 123);
          ++attempts;
          held = socket;
        } else {
          QFAIL("Unexpected service operation");
        }
      });
    });
    Desktop app;
    QVERIFY(app.open());
    QSignalSpy quit(&app.engine, &QQmlEngine::quit);
    app.win->resize(1100, 800);
    QTest::keyClick(app.win, Qt::Key_Comma, Qt::ControlModifier);
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    auto *search = app.item("preferencesSearch");
    auto *restart = app.item("restartServer");
    auto *status = app.item("serverStatus");
    QVERIFY(search && restart && status && watch);
    search->forceActiveFocus();
    search->setProperty("text", "server");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(restart->isVisible());
    QCOMPARE(app.item("serverVersion")->property("text").toString(), "0.1.0");
    const auto desktop = app.item("desktopVersion")->property("text").toString();
    QVERIFY(!desktop.isEmpty() && desktop != "0.1.0");
    QVERIFY(!restart->isEnabled());
    QVERIFY(status->property("text").toString().contains("syncing"));
    auto idle = [&] {
      reply(watch, {{"revision", 1}, {"backgroundMail", QJsonObject{{"run", 1}}}});
    };
    idle();
    QTRY_VERIFY(restart->isEnabled());
    QCOMPARE(restart->height(), 36);
    QTRY_VERIFY(restart->mapToScene({}).x() > 640);
    app.win->resize(640, 480);
    QTRY_VERIFY(restart->mapToScene({}).x() < 200);
    restart->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(attempts, 1);
    QVERIFY(held && !restart->isEnabled());
    QVERIFY(status->property("text").toString().contains("Restarting"));
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(!restart->isVisible());
    watch = nullptr;
    reply(held, {{"stopped", false}});
    QTRY_VERIFY(watch && watch->state() == QLocalSocket::ConnectedState);
    idle();
    QTRY_VERIFY(status->property("text").toString().contains("Server busy"));
    QVERIFY(!restart->isVisible());
    search->forceActiveFocus();
    search->setProperty("text", "About");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(restart->hasActiveFocus());
    app.click("restartServer");
    QTRY_COMPARE(attempts, 2);
    old.close();
    reply(held, {{"stopped", true}});
    QTRY_COMPARE(app.item("serverVersion")->property("text").toString(), desktop);
    // The real replacement is disposable. A second restart would lose mail.
    QVERIFY(!restart->isEnabled());
    QTRY_VERIFY(!app.ids().isEmpty());
    QCOMPARE(quit.count(), 0);
    QVERIFY(app.popupVisible("preferencesSheet"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QVERIFY(plunder({"archive", "work:1"}));
    QTRY_COMPARE(app.current("id").toInt(), 2);
    app.call("preferences");
    search->forceActiveFocus();
    search->setProperty("text", "Version");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(restart->isVisible());
    QVERIFY(plunder({"shutdown"}));
    QTRY_COMPARE(app.item("serverVersion")->property("text").toString(), "Disconnected");
    QTRY_VERIFY(restart->isEnabled());
    app.click("restartServer");
    QTRY_COMPARE(app.item("serverVersion")->property("text").toString(), desktop);
    QCOMPARE(quit.count(), 0);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void mailPresets() {
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    auto *commands = app.win->property("commands").value<QObject *>();
    auto sequence = [&](const char *name) {
      return commands->property(name).value<QObject *>()->property("sequence").toString();
    };
    auto select = [&](int index) {
      app.call("preferences");
      QTRY_VERIFY(app.popupVisible("preferencesSheet"));
      for (int i = 0; i < 2; ++i) QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
      auto *preset = app.item("shortcutPreset");
      QTRY_VERIFY(preset->isVisible());
      preset->forceActiveFocus();
      while (preset->property("currentIndex").toInt() < index) {
        const auto previous = preset->property("currentIndex").toInt();
        QTest::keyClick(app.win, Qt::Key_Down);
        QTRY_COMPARE(preset->property("currentIndex").toInt(), previous + 1);
      }
      if (const auto dir = qEnvironmentVariable("PLUNDER_SAFE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/" + preset->property("currentText").toString() + ".png"));
      }
      QTest::keyClick(app.win, Qt::Key_Escape);
      QTRY_VERIFY(app.win->property("navigating").toBool());
    };
    const auto initial = app.ids();
    select(1);
    QCOMPARE(sequence("forward"), "F");
    QCOMPARE(sequence("replyAll"), "A");
    QTest::keyClick(app.win, Qt::Key_U, Qt::ShiftModifier);
    QTRY_VERIFY(app.current("unread").toBool());
    QTest::keyClick(app.win, Qt::Key_I, Qt::ShiftModifier);
    QTRY_VERIFY(!app.current("unread").toBool());
    QTRY_VERIFY(app.win->property("sampleSelection").value<QObject *>()->property("available").toBool());
    QTest::keyClick(app.win, Qt::Key_X);
    QTest::keyClick(app.win, Qt::Key_J);
    QTest::keyClick(app.win, Qt::Key_X);
    QTRY_COMPARE(app.win->property("sampleSelection").value<QObject *>()->property("count").toInt(), 2);
    QTest::keyClick(app.win, Qt::Key_NumberSign, Qt::ShiftModifier);
    QTRY_COMPARE(app.ids().size(), initial.size() - 2);
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(app.ids(), initial);
    select(3);
#ifdef Q_OS_LINUX
    QCOMPARE(sequence("forward"), "Ctrl+F");
    QTest::keyClick(app.win, Qt::Key_Delete);
    QTRY_COMPARE(app.ids().size(), initial.size() - 1);
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(app.ids(), initial);
#endif
    select(4);
    QCOMPARE(sequence("forward"), "Ctrl+Shift+F");
    QCOMPARE(sequence("replyAll"), "Ctrl+Shift+R");
    const auto unread = app.current("unread");
    QTest::keyClick(app.win, Qt::Key_U, Qt::ControlModifier | Qt::ShiftModifier);
    QTRY_VERIFY(app.current("unread") != unread);
    Desktop reopened;
    reopened.settingsPath = app.settingsPath;
    QVERIFY(reopened.open());
    QCOMPARE(reopened.win->property("commands").value<QObject *>()->property("presetName").toString(), "Apple Mail");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
    QVERIFY2(reopened.errors.isEmpty(), qPrintable(reopened.errors.join('\n')));
  }

  void outlookShortcuts() {
#ifndef Q_OS_LINUX
    QSKIP("Ctrl+Q is a native menu shortcut on macOS");
#endif
    Desktop app;
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    for (int i = 0; i < 2; ++i)
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    auto *preset = app.item("shortcutPreset");
    QTRY_VERIFY(preset->isVisible());
    preset->forceActiveFocus();
    for (int i = 0; i < 3; ++i)
      QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(preset->property("currentText").toString(), QString("Outlook"));
    if (const auto dir = qEnvironmentVariable("PLUNDER_SAFE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(100);
      QVERIFY(app.win->grabWindow().save(dir + "/outlook.png"));
    }
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QTest::keyClick(app.win, Qt::Key_U, Qt::ControlModifier);
    QTRY_VERIFY(app.current("unread").toBool());
    QTest::keyClick(app.win, Qt::Key_Q, Qt::ControlModifier);
    QTRY_VERIFY(!app.current("unread").toBool());
    QTest::keyClick(app.win, Qt::Key_Q, Qt::ControlModifier);
    QVERIFY(!app.current("unread").toBool());
    QVERIFY(!app.item("keepRunning")->isVisible());
    Desktop reopened;
    reopened.settingsPath = app.settingsPath;
    QVERIFY(reopened.open());
    auto *registry = reopened.win->property("commands").value<QObject *>();
    QCOMPARE(registry->property("markRead").value<QObject *>()->property("sequence").toString(), "Ctrl+Q");
    QCOMPARE(registry->property("quit").value<QObject *>()->property("sequence").toString(), "");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
    QVERIFY2(reopened.errors.isEmpty(), qPrintable(reopened.errors.join('\n')));
  }

  void captureShortcuts() {
    Desktop app;
    QVERIFY(app.open());
    auto *commands = app.win->property("commands").value<QObject *>();
    QVERIFY(commands->setProperty("preset", 1)); // Gmail binds Trash to # and Shift+#.
    const auto initial = app.ids();
    const QKeySequence privacy("Ctrl+Shift+P");
    const QKeySequence trash("Shift+#");
    QVERIFY(activateCaptureShortcut(app.win, privacy));
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    QVERIFY(!activateCaptureShortcut(app.win, trash));
    QCOMPARE(app.ids(), initial);
    QVERIFY(activateCaptureShortcut(app.win, privacy));
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QVERIFY(activateCaptureShortcut(app.win, trash));
    QTRY_COMPARE(app.ids(), initial.mid(1));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void quitStopsService() {
    Desktop app;
    QVERIFY(app.open());
    QSignalSpy quit(&app.engine, &QQmlEngine::quit);
    const QDir runtime(qEnvironmentVariable("PLUNDER_RUNTIME_DIR"));
    const auto sockets = runtime.entryList({"mail-v*.sock"}, QDir::System);
    QCOMPARE(sockets.size(), 1);
    const auto socket = runtime.filePath(sockets.first());
    QVERIFY(QFileInfo::exists(socket));
    QVERIFY(plunder({"status"}));
    QTest::keyClick(app.win, Qt::Key_Q, Qt::ControlModifier);
#ifdef Q_OS_LINUX
    QTRY_VERIFY(app.item("keepRunning") && app.item("keepRunning")->hasActiveFocus());
    QCOMPARE(quit.count(), 0);
    QVERIFY(plunder({"status"}));
    if (const auto dir = qEnvironmentVariable("PLUNDER_SAFE_CAPTURE"); !dir.isEmpty())
      QVERIFY(app.win->grabWindow().save(dir + "/quit.png"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.item("keepRunning")->isVisible());
    QVERIFY(plunder({"status"}));
    QTest::keyClick(app.win, Qt::Key_Q, Qt::ControlModifier);
    QTRY_VERIFY(app.item("keepRunning")->hasActiveFocus());
    app.click("confirmQuit");
#endif
    QTRY_COMPARE(quit.count(), 1);
    // Observe shutdown before the test fixture can terminate the service.
    QTRY_VERIFY(!QFileInfo::exists(socket));
    QVERIFY(!plunder({"status"}));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void sharedMailbox() {
    QTemporaryDir dir;
    Theme theme(dir.path());
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
    QCOMPARE(engine.rootObjects().size(), 1);
    auto *win = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(win);
    QVERIFY(QTest::qWaitForWindowActive(win));
    QTRY_VERIFY(win->property("ready").toBool());
    auto current = [win] { return win->property("current").value<QJSValue>(); };
    QCOMPARE(current().property("id").toInt(), 1);

    QProcess cli;
    const auto path = QCoreApplication::applicationDirPath() + "/plunder";
    cli.start(path, {"archive", "1"});
    QVERIFY(cli.waitForFinished(5000));
    QCOMPARE(cli.exitCode(), 0);
    QTRY_COMPARE(current().property("id").toInt(), 2);

    QTest::keyClick(win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(win->property("position").toInt(), 1);
    cli.start(path, {"--json", "list"});
    QVERIFY(cli.waitForFinished(5000));
    QCOMPARE(cli.exitCode(), 0);
    auto rows = QJsonDocument::fromJson(cli.readAllStandardOutput()).array();
    QVERIFY(!rows.isEmpty());
    QCOMPARE(rows.first().toObject()["id"].toInt(), 1);
    // A move made elsewhere must retire the previous desktop Undo button.
    auto *toast = win->findChild<QQuickItem *>("moveToast");
    QVERIFY(toast);
    QTest::keyClick(win, Qt::Key_E);
    QTRY_VERIFY(toast->isVisible());
    cli.start(path, {"trash", "1"});
    QVERIFY(cli.waitForFinished(5000));
    QCOMPARE(cli.exitCode(), 0);
    QTRY_VERIFY(!toast->isVisible());

    cli.start(path, {"shutdown"});
    QVERIFY(cli.waitForFinished(5000));
    QCOMPARE(cli.exitCode(), 0);
    QTRY_VERIFY(win->property("disconnected").toBool());
    auto *compose = win->findChild<QQuickItem *>("composeButton");
    auto *menuCompose = win->findChild<QQuickItem *>("menuCompose");
    QVERIFY(compose && menuCompose);
    QTRY_VERIFY(!compose->isEnabled());
    QVERIFY(!menuCompose->isEnabled());
    QTest::keyClick(win, Qt::Key_N, Qt::ControlModifier);
    QVERIFY(win->property("navigating").toBool());
  }

  void selectionAndFocus() {
    QTemporaryDir dir;
    Theme theme(dir.path());
    QStringList errors;
    QQmlApplicationEngine engine;
    connect(&engine, &QQmlEngine::warnings, this,
            [&](const QList<QQmlError> &warnings) {
              for (const auto &warning : warnings)
                errors.append(warning.toString());
            });
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
    QCOMPARE(engine.rootObjects().size(), 1);
    auto *win = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QVERIFY(win);
    QVERIFY(QTest::qWaitForWindowActive(win));
    QTRY_VERIFY(win->property("ready").toBool());
    auto *list = win->findChild<QQuickItem *>("conversations");
    QVERIFY(list);
    auto id = [&] {
      return win->property("current").value<QJSValue>().property("id").toInt();
    };
    auto click = [&](QQuickItem *item) {
      QTest::mouseClick(
          win, Qt::LeftButton, {},
          item->mapToScene(item->boundingRect().center()).toPoint());
    };

    // Archiving selects the neighbor. Undo puts the row back above it without
    // changing which message is selected.
    QCOMPARE(id(), 1);
    QTest::keyClick(win, Qt::Key_E);
    QTRY_COMPARE(id(), 2);
    QTest::keyClick(win, Qt::Key_J);
    QCOMPARE(id(), 3);
    QTest::keyClick(win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(win->property("position").toInt(), 2);
    QCOMPARE(id(), 3);

    // The selection stays visible when a scrolled list changes length.
    win->resize(1000, 480);
    for (int i = 0; i < 6; ++i)
      QTest::keyClick(win, Qt::Key_J);
    QCOMPARE(id(), 9);
    const auto count = list->property("count").toInt();
    QTest::keyClick(win, Qt::Key_E);
    QTRY_COMPARE(list->property("count").toInt(), count - 1);
    QCOMPARE(id(), 10);
    auto visible = [&] {
      const auto top = win->property("position").toInt() * 96.0;
      const auto y = list->property("contentY").toDouble() -
                     list->property("originY").toDouble();
      return top >= y && top + 96 <= y + list->height();
    };
    QTRY_VERIFY(visible());

    // The drawer opens on the current mailbox and arrows move within it.
    QVERIFY(QMetaObject::invokeMethod(win, "openDrawer"));
    auto focused = [&] {
      return win->activeFocusItem() ? win->activeFocusItem()->objectName()
                                    : QString();
    };
    QTRY_COMPARE(focused(), QString("nav-inbox"));
    QTest::keyClick(win, Qt::Key_Down);
    QCOMPARE(focused(), QString("nav-stars"));
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(win->property("navigating").toBool());
    QTRY_VERIFY(list->hasActiveFocus());

    // A menu takes focus, runs its command and gives focus back.
    auto *label = win->findChild<QQuickItem *>("label");
    QVERIFY(label);
    click(label);
    QTRY_VERIFY(!win->property("navigating").toBool());
    QTest::keyClick(win, Qt::Key_Down);
    QTest::keyClick(win, Qt::Key_Return);
    QTRY_COMPARE(
        win->property("current").value<QJSValue>().property("label").toString(),
        QString("Travel"));
    QTRY_VERIFY(win->property("navigating").toBool());

    // An empty result says so and offers a way out.
    QVERIFY(QMetaObject::invokeMethod(win, "setQuery",
                                      Q_ARG(QVariant, QVariant("zzzz"))));
    QTRY_COMPARE(list->property("count").toInt(), 0);
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_COMPARE(list->property("count").toInt(), count - 1);
    QVERIFY2(errors.isEmpty(), qPrintable(errors.join('\n')));
  }

  void sharedCommandAvailability() {
    Desktop app;
    QVERIFY(app.open());
    auto *commands = app.win->property("commands").value<QObject *>();
    QVERIFY(commands);
    const auto entries = commands->property("entries").value<QJSValue>();
    QSet<QString> ids, shortcuts;
    for (int i = 0; i < entries.property("length").toInt(); ++i) {
      auto *command = entries.property(i).toQObject();
      QVERIFY(command);
      const auto id = command->objectName();
      QVERIFY(!id.isEmpty() && !ids.contains(id));
      ids.insert(id);
      const auto sequence = command->property("sequence").toString();
      if (!sequence.isEmpty()) {
        QVERIFY2(!shortcuts.contains(sequence), qPrintable(sequence));
        shortcuts.insert(sequence);
      }
    }
    QVERIFY(ids.contains("mailbox.undo"));
    QVERIFY(shortcuts.contains("Ctrl+N"));
    auto *archive = app.item("archive");
    auto *reply = app.item("reply");
    auto *undo = app.item("menuUndo");
    auto *compose = app.item("composeButton");
    auto *menuCompose = app.item("menuCompose");
    QVERIFY(archive && reply && undo && compose && menuCompose);
    auto action = [](QObject *item) {
      return item->property("action").value<QObject *>();
    };
    QVERIFY(action(archive));
    QVERIFY(action(compose));
    QCOMPARE(action(compose), action(menuCompose));
    QCOMPARE(action(archive)->objectName(), QString("message.archive"));
    QCOMPARE(archive->property("hint").toString(), QString("E"));
    QCOMPARE(archive->width(), 36.0);
    QCOMPARE(archive->height(), 36.0);
    QCOMPARE(reply->property("hint").toString(), QString("Ctrl R"));
    QVERIFY(!undo->isEnabled());

    QTRY_VERIFY(app.win->property("loaded").toBool());
    QTRY_VERIFY(archive->isEnabled() && archive->isVisible());
    QSignalSpy triggered(action(archive), SIGNAL(triggered(QObject*)));
    app.click("archive");
    QCOMPARE(triggered.count(), 1);
    QTRY_COMPARE(app.current("id").toInt(), 2);
    app.click("more");
    QTRY_VERIFY(app.popupVisible("moreMenu"));
    QTRY_VERIFY(undo->isEnabled());
    QCOMPARE(undo->height(), 36.0);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(!app.popupVisible("moreMenu"));
    QTRY_COMPARE(app.win->property("position").toInt(), 1);
    QCOMPARE(app.current("id").toInt(), 2);
    QVERIFY(!undo->isEnabled());

    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_VERIFY(app.item("toastUndo")->isVisible());
    app.click("toastUndo");
    QTRY_VERIFY(!app.item("moveToast")->isVisible());
    QTRY_COMPARE(app.win->property("position").toInt(), 2);

    app.call("navigate", "drafts");
    QTRY_VERIFY(!archive->isVisible());
    QVERIFY(!action(archive)->property("enabled").toBool());
    QCOMPARE(reply->property("text").toString(), QString("Edit draft"));
    QTest::keyClick(app.win, Qt::Key_E);
    QTest::keyClick(app.win, Qt::Key_R, Qt::ControlModifier);
    QTRY_VERIFY(app.item("draftBody")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_S, Qt::ControlModifier);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QCOMPARE(app.ids().size(), 2);
    QVERIFY(!undo->isEnabled());

    app.call("navigate", "trash");
    QTRY_VERIFY(app.ids().isEmpty());
    QVERIFY(!archive->isEnabled());
    QVERIFY(!reply->isEnabled());
    QVERIFY(compose->isEnabled());
    QTest::keyClick(app.win, Qt::Key_R, Qt::ControlModifier);
    QVERIFY(app.win->property("navigating").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void commandHelpAndModalFocus() {
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(800, 1000);
    QTRY_VERIFY(app.win->property("narrow").toBool());
    QTRY_VERIFY(app.item("more")->mapToScene({0, 0}).x() < app.win->width());
    app.click("more");
    QTRY_VERIFY(app.popupVisible("moreMenu"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("moreMenu"));
    QVERIFY(app.win->property("reading").toBool());
    app.click("more");
    QTRY_VERIFY(app.popupVisible("moreMenu"));
    app.click("menuHelp");
    QTRY_VERIFY(app.popupVisible("shortcutsSheet"));
    QVERIFY(!app.popupVisible("moreMenu"));
    QTest::keyClick(app.win, Qt::Key_E);
    QTest::keyClick(app.win, Qt::Key_J);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QVERIFY(app.win->property("reading").toBool());
    QCOMPARE(app.current("id").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_Comma, Qt::ControlModifier);
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QCOMPARE(app.current("id").toInt(), 1);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void pluginCommands() {
    QVERIFY(plunder({"follow-ups", "enable", "work"}));
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    auto *registry = app.win->property("commands").value<QObject *>();
    auto *follow = registry->property("followUp").value<QObject *>();
    auto *check = registry->property("checkDraft").value<QObject *>();
    QVERIFY(follow && check);
    QTRY_VERIFY(follow->property("enabled").toBool());
    QVERIFY(!check->property("enabled").toBool());
    auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = {}) {
      QTest::keyClick(app.win, k, mods);
    };
    const auto chord = Qt::ControlModifier | Qt::ShiftModifier;
    key(Qt::Key_F, chord);
    QTRY_VERIFY(app.popupVisible("reminderPopover"));
    key(Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("reminderPopover"));
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    key(Qt::Key_Tab, Qt::ControlModifier);
    key(Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(app.item("shortcutPreset")->isVisible());
    auto *binding = app.item("binding-plugin.draft-tools.check");
    auto *use = app.item("reassign-plugin.draft-tools.check");
    QVERIFY(binding && use);
    binding->forceActiveFocus(Qt::TabFocusReason);
    key(Qt::Key_Return);
    key(Qt::Key_F, chord);
    QTRY_VERIFY(use->isVisible());
    QCOMPARE(check->property("sequence").toString(), QString("Ctrl+Shift+D"));
    use->forceActiveFocus(Qt::TabFocusReason);
    if (auto path = qEnvironmentVariable("PLUNDER_CONFLICT_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(200);
      QVERIFY(app.win->grabWindow().save(path));
    }
    key(Qt::Key_Space);
    QTRY_COMPARE(check->property("sequence").toString(), QString("Ctrl+Shift+F"));
    QVERIFY(follow->property("sequence").toString().isEmpty());
    key(Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    app.call("navigate", "drafts");
    QTRY_VERIFY(check->property("available").toBool());
    key(Qt::Key_F, chord);
    QTRY_VERIFY(app.popupVisible("draftReview"));
    QTRY_VERIFY(app.item("draftReviewDone")->hasActiveFocus());
    QCOMPARE(app.item("subjectDecision")->property("text").toString(), QString("Subject check passed"));
    if (auto path = qEnvironmentVariable("PLUNDER_CHECK_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(path));
    }
    key(Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("draftReview"));
    app.win->resize(800, 1000);
    key(Qt::Key_J);
    QTRY_COMPARE(app.current("accountId").toString(), QString("personal"));
    key(Qt::Key_Return);
    QTRY_VERIFY(app.item("checkDraft")->isVisible());
    app.click("checkDraft");
    QTRY_VERIFY(app.popupVisible("draftReview"));
    app.click("draftReviewDone");
    QTRY_VERIFY(!app.popupVisible("draftReview"));
    QVERIFY(plunder({"follow-ups", "disable", "work"}));
    QTRY_VERIFY(!follow->property("registered").toBool());
    QVERIFY(check->property("registered").toBool());
  }

  void shortcutPreferences() {
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    auto *registry = app.win->property("commands").value<QObject *>();
    auto sequence = [&](const char *name) {
      return registry->property(name).value<QObject *>()->property("sequence").toString();
    };
    auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = {}) {
      QTest::keyClick(app.win, k, mods);
    };
    auto open = [&] {
      app.call("preferences");
      QTRY_VERIFY(app.popupVisible("preferencesSheet"));
      key(Qt::Key_Tab, Qt::ControlModifier);
      key(Qt::Key_Tab, Qt::ControlModifier);
      QTRY_VERIFY(app.item("shortcutPreset")->isVisible());
    };
    auto *archive = app.item("binding-message.archive");
    auto *use = app.item("reassign-message.archive");
    QVERIFY(archive && use);
    const auto initial = app.ids();
    const auto starred = app.current("starred");
    open();
    archive->forceActiveFocus();
    key(Qt::Key_Return);
    key(Qt::Key_S);
    QTRY_VERIFY(use->isVisible());
    QCOMPARE(sequence("archive"), QString("E"));
    QCOMPARE(sequence("star"), QString("S"));
    QCOMPARE(app.current("starred"), starred);
    QCOMPARE(app.ids(), initial);
    QTRY_COMPARE(archive->width(), 170.0);
    if (const auto dir = qEnvironmentVariable("PLUNDER_SAFE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(100);
      QVERIFY(app.win->grabWindow().save(dir + "/conflict.png"));
    }
    key(Qt::Key_Return);
    QCOMPARE(sequence("archive"), QString("E"));
    key(Qt::Key_Escape);
    QTRY_VERIFY(!use->isVisible());
    QVERIFY(app.popupVisible("preferencesSheet"));
    QTRY_COMPARE(archive->width(), 44.0);
    app.click("binding-message.archive");
    QTRY_VERIFY(registry->property("recording").toBool());
    key(Qt::Key_Q, Qt::ControlModifier);
    QVERIFY(app.win->property("ready").toBool());
    key(Qt::Key_S);
    QTRY_VERIFY(use->isVisible());
    key(Qt::Key_Tab);
    key(Qt::Key_Tab);
    QTRY_VERIFY(use->hasActiveFocus());
    key(Qt::Key_Space);
    QTRY_COMPARE(sequence("archive"), QString("S"));
    QCOMPARE(sequence("star"), QString());
    QCOMPARE(app.item("archive")->property("hint").toString(), QString("S"));
    key(Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    key(Qt::Key_S);
    QTRY_COMPARE(app.ids().size(), initial.size() - 1);
    key(Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(app.ids(), initial);
    open();
    app.click("reset-message.archive");
    QTRY_COMPARE(sequence("archive"), QString("E"));
    app.click("reset-message.star");
    QTRY_COMPARE(sequence("star"), QString("S"));
    app.click("binding-message.star");
    key(Qt::Key_G);
    key(Qt::Key_S);
    key(Qt::Key_Return);
    QTRY_COMPARE(sequence("star"), QString("G, S"));
    {
      Desktop other;
      other.settingsPath = app.settingsPath;
      QVERIFY(other.open(false, nullptr, true));
      auto *saved = other.win->property("commands").value<QObject *>();
      QCOMPARE(saved->property("star").value<QObject *>()->property("sequence").toString(), "G, S");
    }
    key(Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    key(Qt::Key_G);
    key(Qt::Key_S);
    QTRY_VERIFY(app.current("starred") != starred);
    open();
    app.click("binding-message.archive");
    key(Qt::Key_G);
    QTRY_VERIFY(use->isVisible());
    key(Qt::Key_Escape);
    app.item("shortcutPreset")->forceActiveFocus();
    key(Qt::Key_Down);
    QTRY_VERIFY(app.item("confirmShortcuts")->isVisible());
    key(Qt::Key_Escape);
    QTRY_COMPARE(sequence("star"), QString("G, S"));
    app.item("shortcutPreset")->forceActiveFocus();
    key(Qt::Key_Down);
    QTRY_VERIFY(app.item("confirmShortcuts")->isVisible());
    app.click("confirmShortcuts");
    QTRY_COMPARE(sequence("compose"), QString("C"));
    app.item("shortcutPreset")->forceActiveFocus();
    key(Qt::Key_Down);
    QTRY_COMPARE(sequence("compose"), QString("M"));
    app.click("singleKeys");
    QTRY_COMPARE(sequence("archive"), QString());
    QCOMPARE(sequence("back"), QString("Esc"));
    key(Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    const auto position = app.win->property("position");
    key(Qt::Key_E);
    key(Qt::Key_J);
    QCOMPARE(app.win->property("position"), position);
    open();
    QCOMPARE(app.ids(), initial);
    {
      Desktop other;
      other.settingsPath = app.settingsPath;
      QVERIFY(other.open(false, nullptr, true));
      auto *saved = other.win->property("commands").value<QObject *>();
      QVERIFY(!saved->property("singleKeys").toBool());
      QCOMPARE(saved->property("star").value<QObject *>()->property("assigned").toString(), "S");
    }
    app.item("restoreShortcuts")->forceActiveFocus(Qt::TabFocusReason);
    key(Qt::Key_Space);
    QTRY_VERIFY(app.item("confirmShortcuts")->isVisible());
    app.click("confirmShortcuts");
    QTRY_COMPARE(sequence("compose"), QString("Ctrl+N"));
    QCOMPARE(sequence("archive"), QString("E"));
    auto *readToggle = app.item("binding-message.read");
    readToggle->forceActiveFocus(Qt::TabFocusReason);
    QTRY_VERIFY(readToggle->mapToScene({0, readToggle->height()}).y() <= app.win->height());
    app.win->resize(640, 480);
    QTRY_VERIFY(archive->mapToScene({0, 0}).x() < 150);
    QTRY_VERIFY(readToggle->mapToScene({0, readToggle->height()}).y() <= app.win->height());
    archive->forceActiveFocus();
    key(Qt::Key_Return);
    key(Qt::Key_S);
    QTRY_VERIFY(use->isVisible());
    QTRY_VERIFY(use->mapToScene({0, use->height()}).y() <= app.win->height());
    key(Qt::Key_Tab);
    key(Qt::Key_Escape);
    QTRY_VERIFY(!use->isVisible());
    QVERIFY(app.popupVisible("preferencesSheet"));
    key(Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void unifiedProfileSettings() {
    QTemporaryDir profile;
    const auto write = [&](const QString &name, const QByteArray &bytes) {
      QFile file(profile.filePath(name));
      QVERIFY(file.open(QIODevice::WriteOnly));
      QCOMPARE(file.write(bytes), bytes.size());
    };
    write("notifications.json", R"({"enabled":true,"quiet":true,"details":false})");
    write("reading.json", R"({"blockImages":false,"blockPixels":true})");
    write("auto-lock.json", R"({"enabled":true,"minutes":5,"desktop":true,"sleep":false})");
    write("profile-schedule.json", R"({"target":"studio","time":"09:30","next":"2027-01-03"})");
    {
      QSettings ini(profile.filePath("mail-layout.ini"), QSettings::IniFormat);
      ini.setValue("shortcuts/preset", "Vim");
      ini.setValue("shortcuts/singleKeys", "false");
      ini.setValue("shortcuts/overrides", R"({"message.star":"G, S"})");
      ini.setValue("shortcuts/keyboardQuit", "confirmed");
      ini.setValue("updates/automatic", "false");
      ini.setValue("session", R"({"active":0,"pages":[{"view":"inbox","pane":"bottom"}]})");
    }
    Desktop app;
    app.settingsPath = profile.filePath("settings.toml");
    QVERIFY(app.open());
    QTRY_COMPARE(app.win->property("readerPosition").toString(), "bottom");
    app.win->setProperty("senderPhotos", true);
    QVERIFY(QFile::exists(app.settingsPath));
    auto *commands = app.win->property("commands").value<QObject *>();
    QCOMPARE(commands->property("presetName").toString(), "Vim");
    QVERIFY(!commands->property("singleKeys").toBool());
    const auto saved = ProfileSettings::read(profile.path());
    QCOMPARE(saved["shortcuts"].toObject()["keyboardQuit"].toString(), "confirmed");
    QCOMPARE(saved["shortcuts"].toObject()["overrides"].toObject()["message.star"].toString(), "G, S");
    QCOMPARE(saved["updates"].toObject()["automatic"], QJsonValue(false));
    QCOMPARE(saved["appearance"].toObject()["senderPhotos"], QJsonValue(true));
    Profiles profiles(profile.path());
    QCOMPARE(profiles.schedule()["target"].toString(), "studio");
    AppLock guard(profile.path(), [](auto finish) { finish(true); });
    AutoLock automatic(profile.path(), guard);
    QCOMPARE(automatic.settings()["minutes"].toInt(), 5);
    // A stale file from the previous version cannot override current privacy choices.
    write("notifications.json", R"({"enabled":true,"quiet":false,"details":true})");
    ProviderSetup provider(profile.path());
    QVERIFY(!provider.alerts()["details"].toBool());
    QVERIFY(provider.alerts()["quiet"].toBool());
    QVERIFY(!provider.blockImages() && provider.blockPixels());
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    auto *preview = app.item("previewLines");
    QTRY_VERIFY(preview && preview->isVisible());
    preview->forceActiveFocus();
    QLockFile busy(app.settingsPath + ".lock");
    QVERIFY(busy.tryLock());
    provider.setImagePolicy(true, true);
    QVERIFY(provider.imagePolicyError() && !provider.blockImages());
    QTest::keyClick(app.win, Qt::Key_Up);
    QCOMPARE(app.win->property("previewLines").toInt(), 1);
    QTRY_VERIFY(app.item("settingsError")->isVisible());
    QVERIFY(preview->hasActiveFocus());
    busy.unlock();
    provider.setImagePolicy(true, true);
    QVERIFY(!provider.imagePolicyError() && provider.blockImages());
    QTest::keyClick(app.win, Qt::Key_Down);
    QTest::keyClick(app.win, Qt::Key_Down);
    const auto next = ProfileSettings::read(profile.path());
    QCOMPARE(next["appearance"].toObject()["previewLines"].toInt(), 3);
    QCOMPARE(next["reading"].toObject()["blockImages"], QJsonValue(true));
    QCOMPARE(next["notifications"], saved["notifications"]);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));

    write("settings.toml", "[broken");
    ProviderSetup closed(profile.path());
    QVERIFY(closed.alertError() && !closed.alerts()["enabled"].toBool());
    QVERIFY(closed.blockImages() && closed.blockPixels());
    AutoLock safe(profile.path(), guard);
    QVERIFY(safe.settings()["enabled"].toBool() && !safe.error().isEmpty());
    QVERIFY(!app.settings->save("appearance", {{"senderIcons", true}}));
    QFile file(app.settingsPath);
    QVERIFY(file.open(QIODevice::ReadOnly));
    QCOMPARE(file.readAll(), "[broken");
  }

  void appearanceSurvivesRestart() {
    // Use another process so a shared QSettings cache cannot hide a missing
    // disk write or an INI boolean that reopens as the string "false".
    const auto saved = qEnvironmentVariable("PLUNDER_TEST_APPEARANCE");
    if (!saved.isEmpty()) {
      QQuickStyle::setStyle("Basic");
      Desktop restored;
      restored.settingsPath = saved;
      QVERIFY(restored.open());
      QCOMPARE(restored.theme.choice(), "tokyo-night");
      QCOMPARE(restored.win->property("listLayout").toString(), "Custom");
      QVERIFY(!restored.win->property("subjectFirst").toBool());
      QCOMPARE(restored.win->property("previewLines").toInt(), 0);
      QVERIFY(restored.win->property("senderPhotos").toBool());
      QVERIFY(restored.win->property("senderIcons").toBool());
      QCOMPARE(restored.win->property("messageSize").toInt(), 18);
      QVERIFY(!restored.win->property("collapseSidebar").toBool());
      QTRY_COMPARE(restored.win->property("readerPosition").toString(), "bottom");
      QTRY_VERIFY(visualChild(restored.item("conversations"), "rowAvatar"));
      QVERIFY(!restored.win->property("commands").value<QObject *>()->property("singleKeys").toBool());
      QVERIFY2(restored.errors.isEmpty(), qPrintable(restored.errors.join('\n')));
      restored.win->setProperty("senderIcons", false);
      return;
    }

    Desktop app;
    QVERIFY(app.open());
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(app.item("listLayout")->isVisible());
    const auto change = [&](const char *name, Qt::Key key) {
      auto *item = app.item(name);
      QVERIFY(item && item->isVisible());
      item->forceActiveFocus();
      QTest::keyClick(app.win, key);
    };
    app.click("darkTheme");
    change("themeChooser", Qt::Key_Down);
    QCOMPARE(app.theme.choice(), "tokyo-night");
    for (int i = 0; i < 4; ++i) change("listLayout", Qt::Key_Down);
    change("subjectFirst", Qt::Key_Space);
    change("previewLines", Qt::Key_Up);
    change("previewLines", Qt::Key_Up);
    change("senderPhotos", Qt::Key_Space);
    // The website switch is only shown with a connected account.
    app.win->setProperty("senderIcons", true);
    change("messageSize", Qt::Key_Down);
    change("collapseSidebar", Qt::Key_Space);
    change("readerPosition", Qt::Key_Down);
    auto *commands = app.win->property("commands").value<QObject *>();
    QVERIFY(QMetaObject::invokeMethod(commands, "toggleSingleKeys", Q_ARG(QVariant, false)));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));

    QProcess child;
    auto env = QProcessEnvironment::systemEnvironment();
    env.remove("PLUNDER_THEME");
    env.insert("PLUNDER_TEST_APPEARANCE", app.settingsPath);
    env.insert("QT_QPA_PLATFORM", "offscreen");
    child.setProcessEnvironment(env);
    child.setProcessChannelMode(QProcess::MergedChannels);
    child.start(QCoreApplication::applicationFilePath(), {"appearanceSurvivesRestart"});
    QVERIFY(child.waitForFinished(20000));
    QVERIFY2(child.exitStatus() == QProcess::NormalExit && child.exitCode() == 0, child.readAll().constData());

    // A second window changing a different choice must not undo the opt-out.
    app.win->setProperty("messageSize", 20);
    Desktop next;
    next.settingsPath = app.settingsPath;
    QVERIFY(next.open());
    QVERIFY(next.win->property("senderPhotos").toBool());
    QVERIFY(!next.win->property("senderIcons").toBool());
    QCOMPARE(next.win->property("messageSize").toInt(), 20);
    Desktop isolated;
    QVERIFY(isolated.open());
    QVERIFY(!isolated.win->property("senderPhotos").toBool());
    QVERIFY(!isolated.win->property("senderIcons").toBool());
    QCOMPARE(isolated.win->property("listLayout").toString(), "SingleStream");
  }

  void appearancePreferences() {
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    auto *list = app.item("conversations");
    auto *scroll = app.item("messageScroll");
    auto row = [&] { return list->property("currentItem").value<QQuickItem *>(); };
    QTRY_VERIFY(row());
    QTRY_COMPARE(row()->height(), 96.0);
    const auto key = app.win->property("selectedContent");
    auto openAppearance = [&] {
      app.call("preferences");
      QTRY_VERIFY(app.popupVisible("preferencesSheet"));
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
      QTRY_VERIFY(app.item("listLayout")->isVisible());
    };
    auto change = [&](const char *name, Qt::Key key = Qt::Key_Down) {
      app.item(name)->forceActiveFocus();
      QTest::keyClick(app.win, key);
    };
    openAppearance();
    QTRY_COMPARE(app.item("readerPosition")->width(), 380.0);
    app.click("darkTheme");
    QTRY_COMPARE(app.theme.choice(), QString("mac-dark"));
    change("systemTheme", Qt::Key_Space);
    QTRY_COMPARE(app.theme.choice(), QString("os"));
    QVERIFY(!app.item("followTheme")->isEnabled());
    app.click("compareLayouts");
    QTRY_VERIFY(app.popupVisible("layoutComparison"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("layoutComparison"));
    QVERIFY(app.popupVisible("preferencesSheet"));
    change("previewLines", Qt::Key_Up);
    QTRY_COMPARE(row()->height(), 78.0);
    change("senderPhotos", Qt::Key_Space);
    QVERIFY(app.win->property("senderPhotos").toBool());
    for (const double height : {56., 32., 40., 78.}) {
      change("listLayout");
      QTRY_COMPARE(row()->height(), height);
      auto *avatar = visualChild(row(), "rowAvatar");
      QVERIFY(avatar);
      QCOMPARE(avatar->width(), qMin(40., height - 8));
      QCOMPARE(avatar->height(), avatar->width());
      QCOMPARE(app.win->property("selectedContent"), key);
    }
    QVERIFY(row()->property("swap").toBool());
    change("readerPosition");
    QTRY_VERIFY(app.win->property("bottom").toBool());
    QTRY_VERIFY(scroll->mapToScene({0, 0}).y() > 320);
    change("messageSize");
    QTRY_COMPARE(app.win->property("messageSize").toInt(), 18);
    change("collapseSidebar", Qt::Key_Space);
    QTRY_VERIFY(app.win->property("wide").toBool());
    app.win->resize(959, 768);
    QTRY_VERIFY(!app.win->property("wide").toBool());
    app.win->resize(960, 768);
    QTRY_VERIFY(app.win->property("wide").toBool());
    change("readerPosition", Qt::Key_Up);
    QTRY_VERIFY(!app.win->property("bottom").toBool());
    QTRY_COMPARE(scroll->width(), 480.0);
    QTRY_COMPARE(list->width(), 280.0);
    change("readerPosition");
    change("readerPosition");
    QTRY_VERIFY(!scroll->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(scroll->isVisible() && !list->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus());
    app.win->resize(640, 480);
    openAppearance();
    QTRY_VERIFY(app.item("readerPosition")->mapToScene({0, 0}).x() < 150);
    QCOMPARE(app.item("readerPosition")->property("currentIndex").toInt(), 2);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void connectedIdentity() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
case "$2" in
 status)
  echo '{"account":"a","generation":"v1","status":"connected"}'
  echo '{"account":"b","generation":"v1","status":"offline"}'
  echo '{"account":"c","generation":"v1","status":"revoked"}'
  echo '{"account":"d","generation":"v1","provider":"gmail","status":"throttled","writable":true}' ;;
 desktop-browse) cat >/dev/null; echo '{"generation":"v1","total":0,"offset":0,"headers":[]}' ;;
 *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open());
    QTRY_COMPARE(app.providers.accounts().size(), 4);
    QSet<QString> hues;
    for (const auto *name : {"a", "b", "c"}) {
      QVariant hue;
      QVERIFY(QMetaObject::invokeMethod(app.win, "accountHue", Q_RETURN_ARG(QVariant, hue),
                                        Q_ARG(QVariant, QString(name))));
      hues.insert(hue.toString());
    }
    QCOMPARE(hues.size(), 3);

    // Clock today, then a day name, then a date.
    auto *live = app.win->property("connectedMail").value<QObject *>();
    const auto day = [live](const QDateTime &when) {
      QVariant text;
      QMetaObject::invokeMethod(live, "day", Q_RETURN_ARG(QVariant, text),
                                Q_ARG(QVariant, when.toSecsSinceEpoch()));
      return text.toString();
    };
    const auto noon = QDate::currentDate().startOfDay().addSecs(12 * 3600);
    QCOMPARE(day(noon), QString());
    QCOMPARE(day(noon.addDays(-1)), QString("Yesterday"));
    const QDate past(QDate::currentDate().year() - 1, 3, 4);
    QCOMPARE(day(past.startOfDay()), QString("Mar 4, %1").arg(past.year()));

    // An account name can be an address, so the privacy screen numbers them.
    app.win->resize(1440, 800);
    app.win->setProperty("manualPrivacy", true);
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    const auto masked = [&](const QString &key) {
      QVariant name;
      QMetaObject::invokeMethod(app.win, "maskedName", Q_RETURN_ARG(QVariant, name), Q_ARG(QVariant, key));
      return name.toString();
    };
    QCOMPARE(masked("provider:b"), QString("Account 2"));
    QCOMPARE(masked("provider:*"), QString("Unified inbox"));
    QCOMPARE(masked("provider:"), QString());
    auto *cover = app.win->findChild<QObject *>("privacyMask")->property("contentItem").value<QQuickItem *>();
    QVERIFY(cover);
    QTRY_VERIFY(drawnText(cover).contains("Account 3"));
    const auto drawn = drawnText(cover);
    for (const auto *name : {"a", "b", "c"})
      QVERIFY(!drawn.contains(name));
    app.win->setProperty("manualPrivacy", false);
    QTRY_VERIFY(!app.popupVisible("privacyMask"));

    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    const auto status = [&](const char *name) {
      auto *item = visualChild(app.win->contentItem(), name);
      return item ? item->property("text").toString() : QString();
    };
    QTRY_COMPARE(status("status-a"), QString("Connected · Read-only"));
    QCOMPARE(status("status-b"), QString("Offline"));
    QCOMPARE(status("status-c"), QString("Sign in needed"));
    QCOMPARE(status("status-d"), QString("Blocked"));
    QVERIFY(app.providers.accounts().last().toMap()["writable"].toBool());
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(200);
      QVERIFY(app.win->grabWindow().save(dir + "/Account-Status.png"));
    }
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void hoverDiffersFromSelection() {
    Desktop app;
    QVERIFY(app.open());
    for (const auto *name : {"light", "tokyo-night"}) {
      app.theme.setChoice(name);
      app.item("messageScroll")->forceActiveFocus();
      auto *selected = visualChild(app.win->contentItem(), "conversation-0");
      auto *hovered = visualChild(app.win->contentItem(), "conversation-1");
      QVERIFY(selected && hovered);
      const auto color = [](QQuickItem *row) { return row->property("color").value<QColor>(); };
      const auto rest = color(hovered);
      QTest::mouseMove(app.win, hovered->mapToScene(hovered->boundingRect().center()).toPoint());
      QTRY_VERIFY(color(hovered) != rest);
      QVERIFY(color(hovered) != color(selected));
      QTest::mouseMove(app.win, QPoint(2, 2));
      QTRY_COMPARE(color(hovered), rest);
    }
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void addAccount() {
    Desktop app;
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write("#!/bin/sh\n"
        "set -eu\n"
        "test \"$1\" = provider\n"
        "if test \"$2\" = status; then\n"
        "  echo '{\"account\":\"lab\",\"status\":\"connected\"}'\n"
        "  exit 0\n"
        "fi\n"
        "test \"$#\" = 3 && test \"$2\" = connect && test \"$3\" = lab || exit 1\n"
        "case \"$(cat)\" in\n"
        "  *'\"access\":\"read-only\"'*'\"provider\":\"imap\"'*'\"secret\":\"synthetic\"'*'\"user\":\"lab@example.invalid\"'*)\n"
        "    touch \"$PLUNDER_RUNTIME_DIR/connected.profile\" ;;\n"
        "  *) echo Authorization >&2; exit 1 ;;\n"
        "esac\n");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("light");
    QVERIFY(app.open());
    auto capture = [&](const QString &name) {
      auto path = qEnvironmentVariable("PLUNDER_SETUP_CAPTURE");
      if (!path.isEmpty()) {
        QTest::qWait(200);
        QVERIFY(app.win->grabWindow().save(path + "/" + name + ".png"));
      }
    };
    app.win->resize(1100, 800);
    app.call("preferences");
    auto *add = app.item("addAccount");
    QTRY_VERIFY(add && add->isVisible() && add->isEnabled());
    capture("Prefs-Accounts-Mac");
    app.win->resize(900, 680);
    QTest::qWait(50);
    app.click("addAccount");
    auto *email = app.item("setupEmail");
    QTRY_VERIFY(email && email->hasActiveFocus());
    QCOMPARE(email->height(), 36.);
    QTRY_COMPARE(email->width(), 520.);
    email->setProperty("text", "lab@example.invalid");
    capture("Start-Email");
    app.click("chooseGmail");
    QTRY_VERIFY(app.item("setupClient")->isVisible());
    QCOMPARE(app.item("setupAccess")->property("currentIndex").toInt(), 0);
    app.click("setupBack");
    app.click("chooseJmap");
    QTRY_VERIFY(app.item("setupHost")->isVisible());
    QVERIFY(!app.item("setupPort")->isVisible());
    app.click("setupBack");
    app.click("chooseImap");
    QTRY_VERIFY(app.item("setupAlias")->hasActiveFocus());
    QCOMPARE(app.item("setupUser")->property("text").toString(), QString("lab@example.invalid"));
    QCOMPARE(app.item("setupPort")->property("text").toString(), QString("993"));
    app.item("setupHost")->setProperty("text", "imap.example.invalid");
    capture("Start-Manual");
    auto *secret = app.item("setupSecret");
    secret->setProperty("text", "denied");
    app.click("setupNext");
    QTRY_VERIFY(app.item("setupProblem")->isVisible());
    QCOMPARE(secret->property("text").toString(), QString());
    app.win->resize(640, 480);
    QTest::qWait(60);
    QTRY_VERIFY(secret->mapToScene(QPointF(0, secret->height())).y() <= 408);
    capture("small");
    app.item("setupAccess")->setProperty("currentIndex", 1);
    secret->setProperty("text", "synthetic");
    secret->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    QTRY_VERIFY(add->hasActiveFocus());
    QVERIFY(!secret->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet"));
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet") && add->isVisible() && add->isEnabled() && !app.providers.busy());
    // The live account replaces the sample rows. Wait for Qt to lay out
    // the new row before using scene coordinates for the second click.
    QSignalSpy frame(app.win,&QQuickWindow::frameSwapped);
    app.win->update();
    QTRY_VERIFY(!frame.isEmpty() && add->isEnabled());
    QCOMPARE(app.providers.accounts().first().toMap()["account"].toString(), QString("lab"));
    app.click("addAccount");
    QTRY_VERIFY(email->isVisible());
    QTRY_VERIFY(email->hasActiveFocus());
    // A late status refresh temporarily disables the form.
    app.providers.refresh();
    QTRY_VERIFY(!app.providers.busy());
    QTRY_VERIFY(email->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(add->hasActiveFocus());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void connectedSendAvailability_data() {
    QTest::addColumn<bool>("writable");
    QTest::addColumn<bool>("configured");
    QTest::newRow("read-only") << false << false;
    QTest::newRow("setup") << true << false;
    QTest::newRow("ready") << true << true;
  }

  void connectedSendAvailability() {
    QFETCH(bool, writable);
    QFETCH(bool, configured);
    Desktop app;
    QVERIFY(QFile(app.dir.filePath("readonly.sqlite")).open(QIODevice::WriteOnly));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    QJsonObject account{{"account","lab"}, {"generation","v1"}, {"provider","gmail"},
                        {"status","connected"}, {"sendSetup",true}, {"writable",writable}};
    if (configured) account.insert("sender", "lab@example.invalid");
    runner.write("#!/bin/sh\ncase \"$2\" in\nstatus) echo '");
    runner.write(QJsonDocument(account).toJson(QJsonDocument::Compact));
    runner.write(R"SH(' ;;
browse|headers) echo '{"account":"lab","generation":"v1","status":"connected","headers":[],"offset":0,"total":0}' ;;
draft) cat >/dev/null; echo '{"revision":1}' ;;
*) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("light");
    QVERIFY(app.open());
    app.win->resize(1440, 1024);
    QTRY_VERIFY(app.item("liveList")->hasActiveFocus() && !app.providers.busy());
    app.call("compose", false);
    QTRY_VERIFY(app.item("draftTo")->hasActiveFocus());
    auto *send = app.item("sendConnected");
    QVERIFY(send->isVisible() && !send->isEnabled());
    QCOMPARE(send->height(), 36.);
    QCOMPARE(app.item("scheduleSend")->isVisible(), configured);
    auto *status = app.item("draftStatus");
    if (!configured)
      QVERIFY(status->property("text").toString().contains(writable ? "Set up sending" : "Read-only"));
    app.item("draftTo")->setProperty("text", "to@example.invalid");
    app.item("draftSubject")->setProperty("text", "Winter field notes");
    app.item("draftBody")->setProperty("text", "Please review the proofs.");
    QTRY_VERIFY(app.item("saveDraft")->isEnabled());
    QCOMPARE(send->isEnabled(), configured);
    const auto capture = [&](const QString &size) {
      if (const auto dir = qEnvironmentVariable("PLUNDER_SEND_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/" + QTest::currentDataTag() + size + ".png"));
      }
    };
    capture("-wide");
    app.win->resize(640, 480);
    QTRY_VERIFY(send->mapToScene({}).x() + send->width() <= 640 && status->width() > 0);
    capture("-small");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void staleSenderSetup_data() {
    QTest::addColumn<bool>("smtp");
    QTest::addColumn<QString>("refreshFailure");
    QTest::newRow("disable") << false << QString();
    QTest::newRow("offline") << true << QString("offline");
    QTest::newRow("partial") << true << QString("partial");
    QTest::newRow("duplicate") << false << QString("duplicate");
    QTest::newRow("enable-smtp") << true << QString();
  }

  void staleSenderSetup() {
    QFETCH(bool, smtp);
    QFETCH(QString, refreshFailure);
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    if (smtp) {
      QFile empty(app.dir.filePath("empty"));
      QVERIFY(empty.open(QIODevice::WriteOnly));
    }
    if (!refreshFailure.isEmpty()) {
      QFile failure(app.dir.filePath("fail-status"));
      QVERIFY(failure.open(QIODevice::WriteOnly));
      failure.write(refreshFailure.toUtf8());
    }
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
status)
  if test -e changed && test -e fail-status; then
    case "$(cat fail-status)" in
      partial) echo '{"account":"other","generation":"v2"}'; echo '{'; exit 0 ;;
      duplicate) echo '{"account":"lab","generation":"v2"}'; echo '{"account":"lab","generation":"v3"}'; exit 0 ;;
    esac
    echo Offline >&2
    exit 1
  fi
  sender=old@example.invalid
  if test -e empty; then sender=; fi
  if test -e changed; then sender=new@example.invalid; fi
  echo '{"account":"lab","provider":"imap","status":"connected","writable":true,"sendSetup":true,"generation":"v1","sender":"'"$sender"'"}' ;;
manage)
  data=$(cat)
  if test -e changed; then touch replay; exit 1; fi
  expected='["old@example.invalid"]'
  if test -e empty; then expected='[]'; fi
  case "$data" in *'"expectedSenders":'"$expected"*) ;; *) exit 1 ;; esac
  touch changed
  echo Stale >&2
  exit 1 ;;
*) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    auto setup = [&] {
      QTRY_VERIFY(!app.providers.busy());
      auto *button = visualChild(app.win->contentItem(), "manage-lab");
      QVERIFY(button);
      QTest::mouseClick(app.win, Qt::LeftButton, {}, button->mapToScene(button->boundingRect().center()).toPoint());
      QTRY_VERIFY(app.item("outgoingSettings")->isVisible());
      QSignalSpy rendered(app.win, &QQuickWindow::frameSwapped);
      app.win->update();
      QTRY_VERIFY(!rendered.isEmpty());
      app.click("outgoingSettings");
      QTRY_VERIFY(app.item("confirmManage")->isVisible());
    };
    QTest::qWait(150);
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty())
      QVERIFY(app.win->grabWindow().save(dir + "/Accounts.png"));
    setup();
    auto *confirm = app.item("confirmManage");
    const auto fields = {"senderAddress", "smtpHost", "smtpLogin", "smtpSecret"};
    if (smtp) {
      QTRY_VERIFY(app.item("senderAddress")->hasActiveFocus());
      if (const auto dir = qEnvironmentVariable("PLUNDER_SEND_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/setup-smtp.png"));
      }
      for (auto field : fields) app.item(field)->setProperty("text", "synthetic");
    }
    confirm->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    if (refreshFailure.isEmpty()) {
      QTRY_COMPARE(app.providers.accounts().first().toMap()["sender"].toString(), "new@example.invalid");
    } else {
      QTRY_VERIFY(!app.providers.error().isEmpty());
      QCOMPARE(app.providers.staleAccounts(), QStringList{"lab"});
      QCOMPARE(app.providers.accounts().size(), 1);
      QCOMPARE(app.providers.accounts().first().toMap()["generation"].toString(), "v1");
    }
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(!confirm->isEnabled());
    if (smtp) {
      for (auto field : fields) {
        QVERIFY(app.item(field)->property("text").toString().isEmpty());
        QVERIFY(!app.item(field)->isEnabled());
      }
    }
    QTRY_VERIFY(app.item("cancelManage")->hasActiveFocus());
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(100);
      QVERIFY(app.win->grabWindow().save(dir + "/StaleSender.png"));
    }
    app.click("confirmManage");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!confirm->isVisible());
    if (!refreshFailure.isEmpty()) {
      QVERIFY(!visualChild(app.win->contentItem(), "manage-lab")->isEnabled());
      QVERIFY(!visualChild(app.win->contentItem(), "access-lab")->isEnabled());
      auto *retry = app.item("retryAccountStatus");
      QTRY_VERIFY(retry->hasActiveFocus());
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/RetryAccounts.png"));
      }
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_VERIFY(!app.providers.busy() && !app.providers.error().isEmpty());
      QVERIFY(!visualChild(app.win->contentItem(), "manage-lab")->isEnabled());
      QVERIFY(QFile::rename(app.dir.filePath("fail-status"), app.dir.filePath("restored")));
      app.click("retryAccountStatus");
      QTRY_VERIFY(!retry->isVisible());
      QTRY_COMPARE(app.providers.accounts().first().toMap()["sender"].toString(), "new@example.invalid");
      QVERIFY(app.providers.staleAccounts().isEmpty());
    }
    setup();
    QTRY_VERIFY(confirm->isEnabled());
    QCOMPARE(confirm->property("text").toString(), "Disable sending");
    QVERIFY(!QFile::exists(app.dir.filePath("replay")));
  }

  void manageAccount() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write("#!/bin/sh\nset -eu\ncd \"$PLUNDER_RUNTIME_DIR\"\n"
        "case \"$2\" in\n"
        "status) echo '{\"account\":\"other\",\"status\":\"connected\"}'\n"
        "test ! -e removed || exit 0\n"
        "filing=null; test ! -e filing || filing='{\"pending\":2,\"unconfirmed\":1}'\n"
        "guard=off; test ! -e required || guard=required\n"
        "write=false; test ! -e editable || write=true\n"
        "state=connected; test ! -e paused || state=disconnected\n"
        "echo '{\"account\":\"lab\",\"sendSetup\":true,\"sender\":\"lab@example.invalid\",\"imapFiling\":'\"$filing\"',\"subjectCheck\":\"'\"$guard\"'\",\"subjectApproval\":\"fixture-grant\",\"writable\":'\"$write\"',\"provider\":\"imap\",\"policy\":{\"days\":90,\"minutes\":15,\"mode\":\"manual\"},\"generation\":\"v1\",\"status\":\"'\"$state\"'\"}' ;;\n"
        "manage) test \"$3\" = lab; data=$(cat)\n"
        "case \"$data\" in *'\"generation\":\"v1\"'*) ;; *) exit 1;; esac\n"
        "case \"$data\" in\n"
        "*'\"action\":\"configure\"'*'\"bodyDays\":14'*'\"days\":null'*'\"mode\":\"poll\"'*) touch configured ;;\n"
        "'{\"action\":\"imap-filing\",\"enabled\":true,\"generation\":\"v1\",\"sender\":\"lab@example.invalid\"}') touch filing ;;\n"
        "'{\"action\":\"imap-filing\",\"enabled\":false,\"generation\":\"v1\"}') mv filing stopped ;;\n"
        "*'\"action\":\"subject-check\"'*'\"permissions\":[\"mail.headers\",\"send.cancel\"]'*'\"required\":true'*) touch required ;;\n"
        "*'\"action\":\"subject-check\"'*'\"expectedApproval\":\"fixture-grant\"'*'\"required\":false'*) mv required revoked ;;\n"
        "*'\"action\":\"disconnect\"'*) touch paused ;;\n"
        "*'\"action\":\"reauthorize\"'*'\"secret\":\"test\"'*) mv paused resumed ;;\n"
        "*'\"action\":\"enable-edits\"'*'\"secret\":\"test\"'*) touch editable ;;\n"
        "*'\"action\":\"disable-edits\"'*) mv editable disabled ;;\n"
        "*'\"action\":\"remove\"'*) touch removed ;;\n"
        "*) exit 1 ;; esac ;;\n"
        "*) exit 1 ;; esac\n");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_COMPARE(app.providers.accounts().size(), 2);
    app.providers.serviceProgress(true, 520, false, false,
        {{"generation", "v1"}, {"checked", 520}, {"estimate", 1200}, {"minutes", 4}});
    auto choose = [&](const char *action) {
      QTRY_VERIFY(!app.providers.editBusy());
      QTest::qWait(50);
      auto *button = visualChild(app.win->contentItem(), "manage-lab");
      QVERIFY(button);
      QTest::mouseClick(app.win, Qt::LeftButton, {}, button->mapToScene(button->boundingRect().center()).toPoint());
      QTRY_VERIFY(app.item(action)->isVisible());
      // The sheet recenters after account-specific actions become visible.
      // Resolve the pointer position only after that layout is rendered.
      QSignalSpy rendered(app.win, &QQuickWindow::frameSwapped);
      app.win->update();
      QTRY_VERIFY(!rendered.isEmpty());
      app.click(action);
      QTRY_VERIFY(app.item("confirmManage")->isVisible());
    };
    choose("syncSettings");
    QTRY_VERIFY(app.item("syncMode")->hasActiveFocus());
    QCOMPARE(app.item("syncDays")->property("text").toString(), "90");
    QCOMPARE(app.item("syncBodyDays")->property("text").toString(), "7");
    if (const auto path = qEnvironmentVariable("PLUNDER_POLICY_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(path));
    }
    app.item("syncHistory")->setProperty("currentIndex", 1);
    // Choosing All time resizes the sheet. Use keyboard activation so
    // cancellation doesn't depend on a pending layout pass.
    app.item("cancelManage")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.item("cancelManage")->isVisible());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("configured")));
    choose("syncSettings");
    QCOMPARE(app.item("syncHistory")->property("currentIndex").toInt(), 0);
    app.item("syncMode")->setProperty("currentIndex", 1);
    app.item("syncBodyDays")->setProperty("text", "366");
    app.click("confirmManage");
    QTRY_VERIFY(app.item("syncBodyDays")->hasActiveFocus());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("configured")));
    app.item("syncBodyDays")->setProperty("text", "14");
    app.item("syncHistory")->setProperty("currentIndex", 1);
    app.item("confirmManage")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("configured")));
    QVERIFY(app.providers.syncing());
    app.providers.serviceProgress(false, 520, false, false);
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(!app.item("defaultSender")->isVisible());
    auto *access = visualChild(app.win->contentItem(), "access-lab");
    QVERIFY(access && access->isVisible());
    access->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.item("reauthorizeSecret")->hasActiveFocus());
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir + "/Prefs-Accounts.png"));
    }
    app.item("reauthorizeSecret")->setProperty("text", "test");
    app.click("confirmManage");
    QTRY_VERIFY(app.providers.accounts().last().toMap()["writable"].toBool());
    choose("sentCopySettings");
    QTRY_VERIFY(app.item("cancelManage")->hasActiveFocus());
    QCOMPARE(app.item("confirmManage")->property("text").toString(), QString("Save copies"));
    app.win->resize(640,480);
    auto *filingButton = app.item("confirmManage");
    QTRY_VERIFY(filingButton->mapToScene(QPointF(filingButton->width(),36)).x() <= 640 &&
                filingButton->mapToScene(QPointF(0,36)).y() <= 480);
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir + "/Filing-small.png"));
    }
    app.win->resize(1100,800);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.item("confirmManage")->isVisible());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("filing")));
    for (bool enable : {true,false}) {
      choose("sentCopySettings");
      auto *confirm = app.item("confirmManage");
      QTRY_VERIFY(app.item("cancelManage")->hasActiveFocus());
      QCOMPARE(confirm->height(),36.);
      QCOMPARE(confirm->property("text").toString(),enable ? QString("Save copies") : QString("Stop saving copies"));
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(dir + (enable ? "/Filing.png" : "/Stop-filing.png")));
      }
      confirm->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_COMPARE(!app.providers.accounts().last().toMap()["imapFiling"].toMap().isEmpty(), enable);
    }
    choose("subjectCheckSettings");
    QTRY_VERIFY(app.item("cancelManage")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.item("confirmManage")->isVisible());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("required")));
    for (const auto expected : {QString("required"), QString("off")}) {
      choose("subjectCheckSettings");
      QTRY_VERIFY(app.item("cancelManage")->hasActiveFocus());
      auto *confirm = app.item("confirmManage");
      QCOMPARE(confirm->height(),36.);
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(dir + "/Check-" + expected + ".png"));
      }
      confirm->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_COMPARE(app.providers.accounts().last().toMap()["subjectCheck"].toString(), expected);
    }
    choose("editAccess");
    QTRY_VERIFY(!app.item("reauthorizeSecret")->isVisible());
    app.item("confirmManage")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.providers.accounts().last().toMap()["writable"].toBool());
    choose("disconnectAccount");
    app.click("confirmManage");
    QTRY_COMPARE(app.providers.accounts().last().toMap()["status"].toString(), QString("disconnected"));
    choose("reauthorizeAccount");
    app.item("reauthorizeSecret")->setProperty("text", "test");
    app.click("confirmManage");
    QTRY_COMPARE(app.providers.accounts().last().toMap()["status"].toString(), QString("connected"));
    choose("removeLiveAccount");
    QTRY_VERIFY(app.item("cancelManage")->hasActiveFocus());
    if (const auto path = qEnvironmentVariable("PLUNDER_REMOVE_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(120);
      const auto center = app.win->contentItem()->boundingRect().center().toPoint();
      QVERIFY(app.win->grabWindow().copy(QRect(center - QPoint(280,180), QSize(560,360))).save(path));
    }
    QTest::keyClick(app.win, Qt::Key_Escape);
    QCOMPARE(app.providers.accounts().size(), 2);
    choose("removeLiveAccount");
    app.click("confirmManage");
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    QCOMPARE(app.providers.accounts().first().toMap()["account"].toString(), QString("other"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void unavailableAccounts() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
status)
  if ! test -e retry; then touch retry; echo Storage >&2; exit 1; fi
  echo '{"account":"lab","status":"connected","generation":"v1"}' ;;
headers|browse) echo '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":0,"headers":[]}' ;;
*) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open());
    auto *check = app.item("accountCheck");
    QTRY_VERIFY(check->isVisible() && !app.providers.busy());
    QVERIFY(!app.item("composeButton")->isEnabled());
    QVERIFY(!app.item("liveList")->isVisible());
    QVERIFY(!app.win->title().contains("Sample"));
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      app.theme.setChoice("light");
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir + "/Account-Problems.png"));
    }
    QQuickItem *retry = nullptr;
    for (auto *child : check->childItems())
      if (child->property("text").toString() == "Retry")
        retry = child;
    QVERIFY(retry && retry->isVisible());
    retry->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!check->isVisible() && app.item("liveList")->hasActiveFocus());
    QCOMPARE(app.win->property("activeView").toString(), QString("provider:*"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void profileWindows() {
    QTemporaryDir root("/tmp/plunder-p-XXXXXX");
    QVERIFY(root.isValid());
    QString opened, base;
    auto launch = [&](const QString &dir, const QString &parent) {
      opened = dir;
      base = parent;
      return true;
    };
    Profiles profiles(root.path(), {}, launch);
    QVERIFY(!profiles.create("../unsafe"));
    QVERIFY(!profiles.create("default"));
    Desktop app;
    QVERIFY(app.open(false,nullptr,false,nullptr,nullptr,&profiles));
    app.win->resize(1100,800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    app.win->findChild<QObject *>("preferencesSheet")->setProperty("page",7);
    auto *field = app.item("profileName");
    QTRY_VERIFY(field && field->isVisible());
    QTRY_VERIFY(field->width() > 250);
    field->forceActiveFocus();
    field->setProperty("text","studio");
    QTest::keyClick(app.win,Qt::Key_Return);
    QTRY_VERIFY(profiles.names().contains("studio"));
    QVERIFY(!profiles.create("studio"));
    QVERIFY(QFile::link(root.path(),root.path()+"/p/link"));
    QVERIFY(!profiles.openProfile("link"));
    auto *button = visualChild(app.win->contentItem(),"switch-studio");
    QVERIFY(button);
    button->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_COMPARE(opened,root.path()+"/p/studio");
    QCOMPARE(base,root.path());
    QVERIFY(!profiles.setSchedule("studio", "24:00"));
    QVERIFY(!profiles.setSchedule("missing", "09:00"));
    auto *clock = app.item("profileClock");
    QTRY_VERIFY(clock && clock->isVisible());
    clock->setProperty("text","09:30");
    auto *save = app.item("saveSchedule");
    QTRY_VERIFY(save && save->isEnabled());
    save->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(profiles.schedule().value("target").toString(), QString("studio"));
    const auto day = QDate::fromString(profiles.schedule().value("next").toString(), Qt::ISODate);
    QVERIFY(day.isValid());
    Profiles second(root.path(), {}, launch);
    QVERIFY(!second.runDue(QDateTime(day,QTime(9,29))));
    opened.clear();
    QVERIFY(second.runDue(QDateTime(day,QTime(9,30))));
    QCOMPARE(opened, root.path()+"/p/studio");
    QVERIFY(!profiles.runDue(QDateTime(day,QTime(10,0))));
    QVERIFY(profiles.runDue(QDateTime(day.addDays(3),QTime(10,0))));
    QVERIFY(!second.runDue(QDateTime(day.addDays(3),QTime(12,0))));
    Profiles child(opened,base,launch);
    QVERIFY(child.schedule().isEmpty());
    QCOMPARE(child.current(),"studio");
    QVERIFY(child.openProfile("default"));
    QCOMPARE(opened,root.path());
    if (const auto dir=qEnvironmentVariable("PLUNDER_LIVE_CAPTURE");!dir.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(dir+"/Prefs-Profiles.png"));
    }
    auto *remove = app.item("clearSchedule");
    QVERIFY(remove && remove->isVisible());
    remove->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(second.schedule().isEmpty());
    app.win->resize(780,650);
    QTRY_VERIFY(field->width() > 200 && field->width() <= field->parentItem()->width());
    QVERIFY2(app.errors.isEmpty(),qPrintable(app.errors.join("\n")));
  }

  void externalDraftRecovery() {
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    QFile script(dir.filePath("editor"));
    DraftFormats formats(script.fileName());
    QSignalSpy done(&formats, &DraftFormats::externalFinished);
    for (const auto &output : {"", "\\357\\273\\277", "\\377", "partial\\000text", "valid"}) {
      QVERIFY(script.open(QIODevice::WriteOnly | QIODevice::Truncate));
      script.write("#!/bin/sh\ncat >/dev/null\nprintf '");
      script.write(output);
      script.write("'\n");
      script.close();
      QVERIFY(script.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner));
      formats.editExternal("Original draft");
      QTRY_COMPARE(done.size(), 1);
      const auto result = done.takeFirst();
      const bool valid = QByteArray(output) == "valid";
      QCOMPARE(result[0].toBool(), valid);
      QCOMPARE(result[1].toString(), valid ? QString("valid") : QString());
    }
    QVERIFY(script.open(QIODevice::WriteOnly | QIODevice::Truncate));
    script.write("#!/bin/sh\ncat >/dev/null\nprintf 'One\\r\\nTwo\\rThree\\342\\200\\250Four\\342\\200\\251Five\\n'\n");
    script.close();
    formats.editExternal("Original");
    QTRY_COMPARE(done.size(), 1);
    const auto lines = done.takeFirst();
    QVERIFY(lines[0].toBool());
    QCOMPARE(lines[1].toString(), "One\nTwo\nThree\nFour\nFive\n");
    // Neither a failed edit nor cancellation may return a partial result
    // or leave it in the next editor session.
    for (bool cancel : {false, true}) {
      QVERIFY(script.open(QIODevice::WriteOnly | QIODevice::Truncate));
      script.write("#!/bin/sh\ncat >/dev/null\nprintf 'partial'\n");
      script.write(cancel ? "touch \"$0.ready\"\nexec sleep 30\n" : "exit 1\n");
      script.close();
      formats.editExternal("Original");
      if (cancel) {
        QTRY_VERIFY(QFileInfo::exists(script.fileName() + ".ready"));
        formats.stopExternal();
      }
      QTRY_COMPARE(done.size(), 1);
      const auto rejected = done.takeFirst();
      QVERIFY(!rejected[0].toBool());
      QVERIFY(rejected[1].toString().isEmpty());
    }
    QVERIFY(script.open(QIODevice::WriteOnly | QIODevice::Truncate));
    script.write("#!/bin/sh\ncat\n");
    script.close();
    formats.editExternal("Retry");
    QTRY_COMPARE(done.size(), 1);
    const auto retry = done.takeFirst();
    QVERIFY(retry[0].toBool());
    QCOMPARE(retry[1].toString(), "Retry");
    // Invalid UTF-16 would be silently replaced while encoding stdin.
    for (const auto &input : {QString(QChar(0xd800)), QString(QChar(0)), QString(2 * 1024 * 1024 + 1, 'x')}) {
      formats.editExternal(input);
      QCOMPARE(done.size(), 1);
      const auto rejected = done.takeFirst();
      QVERIFY(!rejected[0].toBool());
      QVERIFY(rejected[1].toString().isEmpty());
    }
    // Reject overflow even when an otherwise valid prefix was already read.
    // A subsequent invocation must start with an empty buffer.
    for (const int count : {2097153, 2097152, 5}) {
      QVERIFY(script.open(QIODevice::WriteOnly | QIODevice::Truncate));
      script.write("#!/bin/sh\ncat >/dev/null\nprintf '%");
      script.write(QByteArray::number(count));
      script.write("s' x\n");
      script.close();
      formats.editExternal("Original");
      QTRY_COMPARE(done.size(), 1);
      const auto result = done.takeFirst();
      const bool accepted = count <= 2097152;
      QCOMPARE(result[0].toBool(), accepted);
      QCOMPARE(result[1].toString().size(), accepted ? count : 0);
    }
    // Exit successfully with plausible output while most input is still queued.
    QVERIFY(script.open(QIODevice::WriteOnly | QIODevice::Truncate));
    script.write("#!/bin/sh\nprintf 'partial'\n");
    script.close();
    formats.editExternal(QString(2 * 1024 * 1024, 'a'));
    QTRY_COMPARE(done.size(), 1);
    const auto partial = done.takeFirst();
    QVERIFY(!partial[0].toBool());
    QVERIFY(partial[1].toString().isEmpty());
  }

  void pendingReauthorization_data() {
    QTest::addColumn<bool>("inFlight");
    QTest::addColumn<bool>("confirmed");
    QTest::addColumn<bool>("removed");
    QTest::newRow("before-open") << false << false << false;
    QTest::newRow("during-lookup") << true << false << false;
    QTest::newRow("confirmed-while-checking") << true << true << false;
    QTest::newRow("sender-removed") << true << false << true;
  }

  void pendingReauthorization() {
    QFETCH(bool, inFlight);
    QFETCH(bool, confirmed);
    QFETCH(bool, removed);
    Desktop old;
    Desktop fresh(ProviderSetup::ReaderMode::OneShot, old.dir.path());
    QFile marker(old.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(old.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"JS(#!/usr/bin/env node
const fs = require('node:fs')
process.chdir(process.env.PLUNDER_RUNTIME_DIR)
const [, , provider, command, account] = process.argv
const emit = value => console.log(JSON.stringify(value))
const generation = fs.existsSync('approved') ? 'new' : 'old'
const original = 'lab@example.invalid'
const sender = fs.existsSync('removed') ? 'replacement@example.invalid' : original
const row = {account:'lab', generation, id:'held', revision:2, submission:'uncertain',
  subject:'Check delivery', sender:'to@example.invalid', received:1}
if (command === 'status') emit({account:'lab', generation, sender, identities:[sender], status:'connected'})
else if (command === 'headers' || command === 'browse') emit({account, generation, status:'connected', headers:[], total:0, offset:0})
else if (command === 'draft') {
  const v = JSON.parse(fs.readFileSync(0,'utf8'))
  if (v.action === 'list') {
    const headers = fs.existsSync('accepted') ? [] : [row]
    emit({headers, total:headers.length, offset:0})
  } else if (account !== 'lab' || v.id !== row.id || v.revision !== row.revision) process.exit(1)
  else if (v.generation !== generation) {
    console.error('Stale')
    process.exit(1)
  } else if (v.action === 'open') {
    emit({...row, content:{identity:original, recipient:'to@example.invalid',subject:row.subject,body:'Original',format:'plain'}})
  } else if (v.action === 'check-send' && generation === 'old') {
    fs.writeFileSync('checking','',{flag:'wx'})
    const timer = setInterval(() => {
      if (!fs.existsSync('release')) return
      clearInterval(timer)
      console.error('Stale')
      process.exit(1)
    }, 20)
    setTimeout(() => process.exit(1), 15000).unref()
  } else if (v.action === 'check-send' && generation === 'new') {
    fs.writeFileSync('accepted',generation,{flag:'wx'})
    emit({...row,submission:'accepted'})
  } else {
    fs.writeFileSync('unexpected', v.action)
    process.exit(1)
  }
} else process.exit(1)
)JS");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    auto pending = [](Desktop &window) {
      window.theme.setChoice("light");
      QVERIFY(window.open(QGuiApplication::platformName() == "cocoa"));
      QTRY_VERIFY(window.providers.accounts().size() == 1 && !window.providers.busy());
      window.call("navigate", "live:pending");
      QTRY_COMPARE(window.item("liveList")->property("count").toInt(), 1);
    };
    pending(old);
    if (inFlight) {
      old.item("liveList")->forceActiveFocus();
      QTest::keyClick(old.win, Qt::Key_Return);
      QTRY_VERIFY(old.item("checkConnectedSend")->hasActiveFocus());
      QTest::keyClick(old.win, Qt::Key_Space);
      QTRY_VERIFY(QFileInfo::exists(old.dir.filePath("checking")));
    }
    QFile removedSender(old.dir.filePath("removed"));
    if (removed) {
      QVERIFY(removedSender.open(QIODevice::WriteOnly));
      removedSender.close();
    }
    QFile approved(old.dir.filePath("approved"));
    QVERIFY(approved.open(QIODevice::WriteOnly));
    approved.close();
    pending(fresh);
    if (confirmed) {
      fresh.item("liveList")->forceActiveFocus();
      QTest::keyClick(fresh.win, Qt::Key_Return);
      QTRY_VERIFY(fresh.item("checkConnectedSend")->hasActiveFocus());
      fresh.click("checkConnectedSend");
      QTRY_COMPARE(fresh.item("liveList")->property("count").toInt(), 0);
      QVERIFY(QFileInfo::exists(old.dir.filePath("accepted")));
      QVERIFY(!fresh.item("draftBody")->isVisible());
    }
    old.win->requestActivate();
    QTRY_VERIFY(old.win->isActive());
    QSignalSpy refresh(&old.providers, &ProviderSetup::mailReady);
    auto *list = old.item("liveList");
    if (inFlight) {
      QFile release(old.dir.filePath("release"));
      QVERIFY(release.open(QIODevice::WriteOnly));
      release.close();
      QTRY_VERIFY(old.item("draftStatus")->property("text").toString().contains("Pending"));
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty())
        QVERIFY(old.win->grabWindow().save(dir + "/Pending-reauthorized.png"));
      QVERIFY(!old.item("checkConnectedSend")->isVisible());
      QVERIFY(old.item("draftBody")->property("readOnly").toBool());
      QCOMPARE(old.item("draftBody")->property("text").toString(), QString("Original"));
      QTest::keyClick(old.win, Qt::Key_Escape);
    } else {
      list->forceActiveFocus();
      QTRY_VERIFY(list->hasActiveFocus());
      QTest::keyClick(old.win, Qt::Key_Return);
    }
    // Account refresh schedules the list reload on the next event turn.
    QTRY_VERIFY(std::any_of(refresh.cbegin(), refresh.cend(), [](const auto &reply) {
      return reply.at(0).toString() == "draft" && reply.at(2).toString() == "list" &&
             reply.at(4).toString().isEmpty();
    }));
    QTRY_COMPARE(old.providers.accounts().first().toMap().value("generation").toString(), QString("new"));
    if (confirmed) {
      QTRY_COMPARE(list->property("count").toInt(), 0);
      QVERIFY(!old.item("draftBody")->isVisible());
      QVERIFY(!QFileInfo::exists(old.dir.filePath("unexpected")));
      return;
    }
    QTRY_VERIFY(!old.providers.busy() && list->hasActiveFocus());
    QVERIFY(!old.item("draftBody")->isVisible());
    QTest::keyClick(old.win, Qt::Key_Return);
    if (removed) {
      QTRY_VERIFY(old.item("draftBody")->isVisible());
      QVERIFY(!old.item("checkConnectedSend")->isVisible());
      QVERIFY(!old.item("undoConnectedSend")->isVisible());
      QVERIFY(!old.item("sendNowConnected")->isVisible());
      QVERIFY(old.item("draftBody")->property("readOnly").toBool());
      QVERIFY(old.item("pendingSender"));
      QCOMPARE(old.item("pendingSender")->property("text").toString(), QString("lab@example.invalid"));
      QTRY_VERIFY(old.item("draftStatus")->property("text").toString().contains("original sender"));
      QTRY_VERIFY(old.item("closeDraft")->hasActiveFocus());
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty())
        QVERIFY(old.win->grabWindow().save(dir + "/Pending-removed.png"));
      QVERIFY(!QFileInfo::exists(old.dir.filePath("accepted")));
      QVERIFY(!QFileInfo::exists(old.dir.filePath("unexpected")));
      QVERIFY(removedSender.remove());
      old.providers.refresh();
      QTRY_VERIFY(old.item("checkConnectedSend")->isVisible() && !old.providers.busy());
      QVERIFY(!QFileInfo::exists(old.dir.filePath("accepted")));
      old.item("checkConnectedSend")->forceActiveFocus();
      QTest::keyClick(old.win, Qt::Key_Space);
      QTRY_COMPARE(list->property("count").toInt(), 0);
      QVERIFY(QFileInfo::exists(old.dir.filePath("accepted")));
      QVERIFY(!QFileInfo::exists(old.dir.filePath("unexpected")));
      return;
    }
    QTRY_VERIFY(old.item("checkConnectedSend")->hasActiveFocus());
    QVERIFY(old.item("draftBody")->property("readOnly").toBool());
    QVERIFY(!old.item("sendNowConnected")->isVisible());
    QVERIFY(!QFileInfo::exists(old.dir.filePath("accepted")));
    QVERIFY(!QFileInfo::exists(old.dir.filePath("unexpected")));
  }

  void connectedDrafts() {
    Desktop app;
    QFile external(app.dir.filePath("draft-editor"));
    QVERIFY(external.open(QIODevice::WriteOnly));
    external.write("#!/bin/sh\ntest \"$#\" = 0 || exit 1\ntest \"$(cat)\" = j || exit 1\nprintf 'Edited offline'\n");
    external.close();
    QVERIFY(external.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"JS(#!/usr/bin/env node
const fs = require('node:fs')
process.chdir(process.env.PLUNDER_RUNTIME_DIR)
const [, , provider, command, account] = process.argv
if (provider !== 'provider') process.exit(1)
const emit = v => console.log(JSON.stringify(v))
if (command === 'status') {
  emit({account:'another',generation:'v2',status:'connected'})
  emit({account:'lab',generation:'v1',status:'connected',sender:'lab@example.invalid',
    snippets:[{name:'review',body:'{{subject}} for {{recipient}}'}],
    copySender:'lab@example.invalid',identities:fs.existsSync('no-sender') ? ['alias@example.invalid'] : ['lab@example.invalid','alias@example.invalid'],
    alerts:fs.existsSync('muted') ? 'starred' : 'all',
    writing:fs.existsSync('writing') ? JSON.parse(fs.readFileSync('writing','utf8')) : undefined})
} else if (command === 'browse' && account === '*') {
  const filter = JSON.parse(fs.readFileSync(0,'utf8'))
  if (filter.folder !== 'inbox') process.exit(1)
  emit({account,status:'local',total:0,offset:0,headers:[]})
}
else if (account !== 'lab' && account !== '*') process.exit(1)
else if (command === 'manage') {
  const v = JSON.parse(fs.readFileSync(0,'utf8'))
  if (v.action === 'alerts' && v.mode === 'starred' && account === 'lab' && v.generation === 'v1') {
    fs.writeFileSync('muted','')
    emit({})
    process.exit(0)
  }
  if (v.action !== 'writing' || account !== 'lab' || v.generation !== 'v1') process.exit(1)
  const previous=fs.existsSync('writing') ? JSON.parse(fs.readFileSync('writing','utf8')) : {revision:0,format:'plain',undo:10,warn:true}
  if (previous.revision !== v.revision) process.exit(1)
  fs.writeFileSync('writing', JSON.stringify({...previous,...v,revision:v.revision+1}))
  if (v.signature) fs.writeFileSync('signed','')
  emit({})
}
else if (command === 'headers') emit({account, generation:'v1', status:'connected', total:0, offset:0, headers:[]})
else if (command === 'draft') {
  const v = JSON.parse(fs.readFileSync(0,'utf8'))
  const saved = fs.existsSync('draft') && JSON.parse(fs.readFileSync('draft','utf8'))
  if (account === '*' ? v.action !== 'list' : v.generation !== 'v1') process.exit(1)
  if (v.action === 'list') {
    if (v.pending && fs.existsSync('stale-pending')) {
      fs.unlinkSync('stale-pending')
      emit({headers:[{account:'lab',generation:'v1',id:'retired',revision:2,submission:'uncertain',
        subject:'Already reconciled',sender:'Lab',received:1}],total:1,offset:0})
      process.exit(0)
    }
    emit({headers:saved ? [{account:'lab',generation:'v1',id:saved.id,revision:saved.revision,submission:saved.submission,subject:'Draft',sender:'Lab',received:1}] : [], total:saved ? 1 : 0,offset:0})
  } else {
    if (v.action === 'open' && v.id === 'retired') {
      console.error('Stale')
      process.exit(1)
    }
    if (v.action === 'save' && fs.existsSync('conflict')) {
      fs.writeFileSync('stale-id',v.id)
      fs.unlinkSync('conflict')
      console.error('Stale')
      process.exit(1)
    }
    if (fs.existsSync('stale-id') && fs.readFileSync('stale-id','utf8') === v.id) process.exit(1)
    if (saved && !fs.existsSync('stale-id') && (saved.id !== v.id || saved.revision !== v.revision)) process.exit(1)
    if (v.action === 'open') {
      if (fs.existsSync('copy-conflict'))
        saved.copy = {revision:saved.revision-1,confirmed:false}
      emit(saved)
    }
    else if (v.action === 'publish-copy' || v.action === 'check-copy') {
      if (v.content || v.sender !== 'alias@example.invalid' || !saved || !saved.content.files.length) process.exit(1)
      const create = v.action === 'publish-copy'
      if (create === fs.existsSync('copy-attempt')) process.exit(1)
      if (create) fs.writeFileSync('copy-attempt','')
      emit({id:v.id, revision:v.revision, copyRevision:v.revision, copyState:create?'unknown':'confirmed'})
    }
    else if (v.action === 'delete') {
      fs.unlinkSync('draft')
      emit({id:v.id,revision:0})
    } else {
      const result = {id:v.id,revision:v.revision+1,content:v.content}
      if (v.action === 'queue') {
        if (v.sender !== 'lab@example.invalid' || v.content.recipient !== 'to@example.invalid') process.exit(1)
        result.submission=v.scheduleAt ? 'scheduled' : 'queued'
        result.scheduleAt=v.scheduleAt
        if (v.afterSend === "day") fs.writeFileSync('day-action','')
        if (v.repeatAt?.length) {
          if (v.repeatAt.length !== 1 || v.repeatAt[0] <= v.scheduleAt) process.exit(1)
          result.series=true
          fs.writeFileSync('series-approved','')
        }
      }
      if (v.action === 'check-send') {
        if (saved.submission !== 'uncertain') process.exit(1)
        if (fs.existsSync('looked-up')) {
          fs.writeFileSync('accepted','')
          fs.unlinkSync('draft')
          emit({id:v.id, revision:v.revision, submission:'accepted',alreadyConfirmed:true})
          process.exit(0)
        }
        fs.writeFileSync('looked-up','')
        emit(saved)
        process.exit(0)
      }
      if (v.action === 'dispatch') {
        if (saved.submission !== 'queued' || !v.now) process.exit(1)
        if (fs.existsSync('send-hold')) {
          const outcome = fs.readFileSync('send-hold','utf8')
          saved.submission = outcome === 'interrupted' ? 'held' : outcome
          fs.unlinkSync('send-hold')
          fs.writeFileSync('draft',JSON.stringify(saved))
          if (['interrupted','uncertain'].includes(outcome)) process.exit(42)
          emit(saved)
          process.exit(0)
        }
        result.submission='accepted'
        fs.writeFileSync('accepted','')
        fs.unlinkSync('draft')
        emit(result)
        process.exit(0)
      }
      if (v.action === 'attach') {
        result.added = {token:'fixture', name:'Notes.txt', size:40}
        result.content.files.push(result.added)
      }
      fs.writeFileSync('draft',JSON.stringify(result))
      if (v.action === 'checkpoint') fs.writeFileSync('checkpoint','')
      emit(result)
    }
  }
} else process.exit(1)
)JS");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("light");
    QVERIFY(app.open(QGuiApplication::platformName() == "cocoa"));
    const auto sample = app.ids();
    QTRY_COMPARE(app.providers.accounts().size(), 2);
    QTRY_VERIFY(app.win->property("connectedMail").value<QObject *>()->property("canCompose").toBool() && !app.providers.busy());
    QCOMPARE(app.win->property("activeView").toString(), QString("provider:*"));
    auto *compose = visualChild(app.win->contentItem(), "composeButton");
    QVERIFY(compose && compose->isEnabled());
    compose->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    auto *body = app.item("draftBody");
    QTRY_VERIFY(body->isVisible());
    QVERIFY(!app.item("draftAccount")->isVisible());
    auto *from = app.item("connectedFrom");
    QVERIFY(from->isVisible() && from->isEnabled());
    QCOMPARE(from->property("currentText").toString(), QString("another"));
    from->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(from->property("currentText").toString(), QString("lab"));
    auto *identity=app.item("connectedIdentity");
    QTRY_VERIFY(identity->isVisible());
    identity->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win,Qt::Key_Down);
    QTRY_COMPARE(identity->property("currentText").toString(),QString("alias@example.invalid"));
    app.item("draftTo")->setProperty("text","reader@example.invalid");
    app.item("draftSubject")->setProperty("text","Review notes");
    QVERIFY(!app.item("draftCopy")->isVisible());
    body->forceActiveFocus();
    app.item("draftSnippets")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.item("snippetText")->isVisible());
    QTRY_COMPARE(app.item("snippetText")->property("text").toString(), QString("{{subject}} for {{recipient}}"));
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(dir + "/Snippets.png"));
    }
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.item("snippetText")->isVisible());
    body->forceActiveFocus();
    body->setProperty("text", "/review");
    body->setProperty("cursorPosition", 7);
    QTest::keyClick(app.win, Qt::Key_Space, Qt::ControlModifier);
    QTRY_COMPARE(body->property("text").toString(), QString("Review notes for reader@example.invalid"));
    body->setProperty("text", "");
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_J);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("checkpoint")));
    QVERIFY(!from->isEnabled());
    QTRY_VERIFY(app.item("externalEdit")->isEnabled());
    app.click("externalEdit");
    QTRY_COMPARE(body->property("text").toString(),QString("Edited offline"));
    QTRY_VERIFY(app.item("reviewPreviousEdit")->isVisible() && app.item("externalEdit")->isEnabled());
    app.item("reviewPreviousEdit")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("externalComparison"));
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(dir + "/EditorComparison.png"));
    }
    app.item("restoreExternalEdit")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(body->property("text").toString(), QString("j"));
    QTRY_VERIFY(app.item("externalEdit")->isEnabled());
    app.click("externalEdit");
    QTRY_COMPARE(body->property("text").toString(),QString("Edited offline"));
    QTRY_VERIFY(app.item("externalEdit")->isEnabled());
    app.click("externalEdit");
    QTRY_VERIFY(app.item("draftStatus")->property("text").toString().contains("unchanged"));
    QCOMPARE(body->property("text").toString(),QString("Edited offline"));
    QTRY_VERIFY(app.item("attachFile")->isEnabled());
    auto *editor = app.win->findChild<QObject *>("draftEditor");
    QVERIFY(editor && QMetaObject::invokeMethod(editor,"attach",Q_ARG(QVariant,QString("/synthetic/Notes.txt"))));
    QTRY_COMPARE(app.item("draftFiles")->property("count").toInt(),1);
    QTRY_VERIFY(app.item("saveDraft")->isEnabled());
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      const auto center = app.win->contentItem()->boundingRect().center().toPoint();
      QVERIFY(app.win->grabWindow().copy(QRect(center - QPoint(400,340), QSize(800,680))).save(dir + "/Compose.png"));
    }
    app.click("saveDraft");
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    QCOMPARE(app.ids(), sample);
    app.call("navigate", "live:drafts");
    QTRY_COMPARE(app.item("liveList")->property("count").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(body->isVisible());
    QVERIFY(!from->isVisible());
    QCOMPARE(identity->property("currentText").toString(),QString("alias@example.invalid"));
    QCOMPARE(app.item("draftFiles")->property("count").toInt(),1);
    QCOMPARE(body->property("text").toString(), QString("Edited offline"));
    auto *copy = app.item("draftCopy");
    QTRY_VERIFY(copy->isVisible() && copy->isEnabled());
    copy->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(app.item("closeCopy")->hasActiveFocus());
    QTest::keyClick(app.win,Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("copyReview"));
    QVERIFY(!QFileInfo::exists(app.dir.filePath("copy-attempt")));
    app.win->resize(640,480);
    QTRY_VERIFY(copy->mapToScene(QPointF(copy->width(),0)).x() <= app.win->width());
    app.click("draftCopy");
    QTRY_VERIFY(app.item("confirmCopy")->isVisible());
    QVERIFY(app.item("confirmCopy")->mapToScene(QPointF(0,36)).y() < app.win->height());
    QTest::keyClick(app.win,Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("copyReview"));
    app.win->resize(1440,1024);
    QTRY_VERIFY(copy->mapToScene(QPointF(0,0)).x() > 640);
    app.click("draftCopy");
    QTRY_VERIFY(app.item("confirmCopy")->isVisible());
    if (const auto dir=qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      const auto center=app.win->contentItem()->boundingRect().center().toPoint();
      QVERIFY(app.win->grabWindow().copy(QRect(center-QPoint(400,340),QSize(800,680))).save(dir+"/Draft-Copy.png"));
    }
    app.click("confirmCopy");
    QTRY_VERIFY(app.item("copyStatus")->property("text").toString().contains("unconfirmed"));
    app.click("confirmCopy");
    QTRY_VERIFY(app.item("copyStatus")->property("text").toString().contains("copy confirmed"));
    app.click("closeCopy");
    QTRY_VERIFY(!app.popupVisible("copyReview"));
    QCOMPARE(body->property("text").toString(),QString("Edited offline"));
    // An unresolved earlier revision must offer lookup even after a local edit.
    QVERIFY(QFile(app.dir.filePath("copy-conflict")).open(QIODevice::WriteOnly));
    const auto nextRevision = editor->property("savedRevision").toInt() + 1;
    body->setProperty("text", "Edited after conflict");
    QTRY_VERIFY(app.item("saveDraft")->isEnabled());
    app.click("saveDraft");
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    // Closing the editor refreshes accounts before requesting the new list.
    // The provider can briefly be idle while the old revision is still shown.
    auto *draftsView = app.win->property("connectedMail").value<QObject *>();
    // Qt 6.8 exposes this QML row as QJSValue and Qt 6.12 as QVariantMap.
    // QVariant::toMap() handles both without losing the revision.
    QTRY_COMPARE(draftsView->property("current").toMap().value("revision").toInt(), nextRevision);
    QTRY_VERIFY(!draftsView->property("busy").toBool() && !app.providers.busy());
    app.item("liveList")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(body->isVisible() && copy->isEnabled());
    app.click("draftCopy");
    QTRY_VERIFY(app.item("closeCopy")->hasActiveFocus());
    QCOMPARE(app.item("confirmCopy")->property("text").toString(),QString("Check copy"));
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir + "/Draft-Check.png"));
    }
    QTest::keyClick(app.win,Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("copyReview"));
    QCOMPARE(body->property("text").toString(),QString("Edited after conflict"));
    app.click("deleteLocalDraft");
    QTRY_VERIFY(app.item("discardDraft")->isVisible());
    app.click("discardDraft");
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    QTRY_COMPARE(app.item("liveList")->property("count").toInt(), 0);
    QSignalSpy openedAccount(&app.providers, &ProviderSetup::mailReady);
    app.call("navigate", "provider:lab");
    QTRY_VERIFY(std::any_of(openedAccount.cbegin(),openedAccount.cend(),[](const auto &event) {
      return event.at(0).toString() == "headers" && event.at(1).toString() == "lab";
    }));
    QTRY_VERIFY(app.item("liveDrafts")->isEnabled() && !app.providers.busy());
    app.choose("liveDrafts");
    QTRY_VERIFY(app.win->property("connectedMail").value<QObject *>()->property("drafts").toBool() && !app.providers.busy());
    app.call("compose", false);
    QTRY_VERIFY(body->isVisible());
    app.item("draftTo")->setProperty("text","to@example.invalid");
    app.item("draftSubject")->setProperty("text","Synthetic");
    body->setProperty("text","See attached");
    QTRY_VERIFY(app.item("sendConnected")->isEnabled());
    app.click("sendConnected");
    QVERIFY(app.item("draftStatus")->property("text").toString().contains("No file attached"));
    app.click("sendConnected");
    QTRY_VERIFY(app.item("undoConnectedSend")->isVisible());
    QVERIFY(body->property("readOnly").toBool());
    auto loseSender = [&](const QString &state) {
      QFile unavailable(app.dir.filePath("no-sender"));
      QVERIFY(unavailable.open(QIODevice::WriteOnly));
      unavailable.close();
      app.providers.refresh();
      QTRY_VERIFY(!app.providers.busy() && editor->property("sender").toString().isEmpty());
      QCOMPARE(editor->property("seconds").toInt(), 0);
      QVERIFY(body->property("readOnly").toBool());
      QVERIFY(!app.item("sendNowConnected")->isVisible());
      QVERIFY(app.item("undoConnectedSend")->isVisible());
      QCOMPARE(app.item("pendingSender")->property("text").toString(), QString("lab@example.invalid"));
      QTRY_VERIFY(app.item("undoConnectedSend")->hasActiveFocus());
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty())
        QVERIFY(app.win->grabWindow().save(dir + "/Pending-" + state + "-paused.png"));
      QVERIFY(unavailable.remove());
      app.providers.refresh();
      QTRY_VERIFY(!app.providers.busy() && !editor->property("sender").toString().isEmpty());
      QCOMPARE(editor->property("seconds").toInt(), 0);
      QVERIFY(!app.item("sendNowConnected")->isVisible());
      QVERIFY(app.item("draftStatus")->property("text").toString().contains("review"));
      QVERIFY(!QFileInfo::exists(app.dir.filePath("accepted")));
    };
    QVERIFY(editor->property("seconds").toInt() > 0);
    loseSender("queued");
    // Cocoa can expose a terminal-launched window without making it key.
    // Window shortcuts require activation. Exercise the focused button in
    // that case and keep the shortcut assertion on active windows.
    if (QGuiApplication::platformName() == "cocoa" && !app.win->isActive()) {
      QTRY_VERIFY(app.item("undoConnectedSend")->hasActiveFocus());
      QTest::keyClick(app.win, Qt::Key_Space);
    } else {
      QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    }
    QTRY_VERIFY(app.item("sendConnected")->isVisible() && app.item("sendConnected")->isEnabled());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("accepted")));
    app.click("scheduleSend");
    QTRY_VERIFY(app.item("scheduleTomorrow")->hasActiveFocus());
    auto *afterSend = app.item("nextSendAction");
    QTRY_VERIFY(afterSend && afterSend->isVisible());
    afterSend->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QCOMPARE(afterSend->property("choice").toString(), QString("day"));
    app.item("scheduleTomorrow")->forceActiveFocus(Qt::TabFocusReason);
    app.item("scheduleCustom")->setProperty("text","2000-01-01 00:00");
    QVERIFY(!app.item("schedulePick")->isEnabled());
    app.item("scheduleCustom")->setProperty("text",QDateTime::currentDateTime().addDays(2).toString("yyyy-MM-dd HH:mm"));
    QTRY_VERIFY(app.item("schedulePick")->isEnabled());
    app.item("scheduleCustom")->setProperty("text","");
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      const auto center = app.win->contentItem()->boundingRect().center().toPoint();
      QVERIFY(app.win->grabWindow().copy(QRect(center - QPoint(400,340), QSize(800,680))).save(dir + "/Schedule-Send.png"));
    }
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(app.item("draftStatus")->property("text").toString().contains("No file attached"));
    app.click("scheduleSend");
    QTRY_VERIFY(app.item("scheduleTomorrow")->hasActiveFocus());
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(app.item("undoConnectedSend")->isVisible());
    QVERIFY(!app.item("sendNowConnected")->isVisible());
    QVERIFY(app.item("draftStatus")->property("text").toString().contains("Scheduled"));
    QVERIFY(QFileInfo::exists(app.dir.filePath("day-action")));
    loseSender("scheduled");
    app.click("undoConnectedSend");
    QTRY_VERIFY(app.item("sendConnected")->isVisible() && app.item("sendConnected")->isEnabled());
    for (int attempt = 0; attempt < 2; ++attempt) {
      app.click("scheduleSend");
      QTRY_VERIFY(app.item("scheduleRepeat")->isVisible());
      app.click("scheduleRepeat");
      QTRY_VERIFY(app.popupVisible("repeatReview"));
      QVERIFY(!QFileInfo::exists(app.dir.filePath("series-approved")));
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(dir + "/Repeat.png"));
      }
      app.click("approveRepeats");
      QTRY_VERIFY(!app.popupVisible("repeatReview"));
    }
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("series-approved")) && !app.providers.busy());
    app.click("undoConnectedSend");
    QTRY_VERIFY(app.item("cancelRemaining")->isVisible());
    app.click("cancelRemaining");
    QTRY_VERIFY(app.item("sendConnected")->isVisible() && app.item("sendConnected")->isEnabled());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("accepted")));
    app.click("sendConnected");
    app.click("sendConnected");
    QTRY_VERIFY(app.item("sendNowConnected")->isVisible());
    QTRY_VERIFY(app.item("undoConnectedSend")->hasActiveFocus());
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(app.item("sendConnected")->isVisible() && app.item("sendConnected")->isEnabled());
    app.click("sendConnected");
    QVERIFY(app.item("draftStatus")->property("text").toString().contains("No file attached"));
    QVERIFY(!app.item("sendNowConnected")->isVisible());
    app.click("sendConnected");
    QTRY_VERIFY(app.item("sendNowConnected")->isVisible());
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      const auto center = app.win->contentItem()->boundingRect().center().toPoint();
      QVERIFY(app.win->grabWindow().copy(QRect(center - QPoint(400,340), QSize(800,680))).save(dir + "/SendCountdown.png"));
    }
    auto closeAndRefresh = [&] {
      QSignalSpy replies(&app.providers, &ProviderSetup::mailReady);
      QVERIFY(QMetaObject::invokeMethod(editor, "close"));
      QTRY_VERIFY(std::any_of(replies.cbegin(), replies.cend(), [](const auto &reply) {
        return reply.at(0).toString() == "draft" && reply.at(2).toString() == "list";
      }));
      QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    };
    QVERIFY(QMetaObject::invokeMethod(editor, "close"));
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    app.call("navigate", "live:pending");
    QTRY_COMPARE(app.item("liveList")->property("count").toInt(),1);
    QTest::keyClick(app.win,Qt::Key_Return);
    QTRY_VERIFY(app.item("sendNowConnected")->isVisible());
    QCOMPARE(editor->property("seconds").toInt(),0);
    for (const auto state : {QByteArray("blocked"), QByteArray("rejected"), QByteArray("held"), QByteArray("interrupted"), QByteArray("subject-required")}) {
      QFile hold(app.dir.filePath("send-hold"));
      QVERIFY(hold.open(QIODevice::WriteOnly));
      QCOMPARE(hold.write(state),state.size());
      hold.close();
      app.click("sendNowConnected");
      auto *edit = app.item("undoConnectedSend");
      const auto preview = [&] {
        auto *row = visualChild(app.item("liveList"), "providerRow-0");
        return row ? row->property("message").value<QJSValue>().property("preview").toString() : QString();
      };
      if (state == "interrupted") {
        QTRY_COMPARE(editor->property("submission").toString(), QString("review"));
        QVERIFY(body->property("readOnly").toBool());
        QVERIFY(!app.item("sendNowConnected")->isVisible());
        QVERIFY(!app.item("sendConnected")->isVisible());
        QCOMPARE(editor->property("seconds").toInt(), 0);
        closeAndRefresh();
        QTRY_VERIFY(preview().contains("Held for review"));
        app.item("liveList")->forceActiveFocus();
        QTest::keyClick(app.win,Qt::Key_Return);
        QTRY_VERIFY(body->isVisible() && edit->isVisible());
        QCOMPARE(app.item("draftTo")->property("text").toString(), QString("to@example.invalid"));
        QCOMPARE(body->property("text").toString(), QString("See attached"));
        QVERIFY(!QFileInfo::exists(app.dir.filePath("accepted")));
      }
      QTRY_COMPARE(edit->property("text").toString(),QString("Edit draft"));
      QTRY_VERIFY(edit->hasActiveFocus());
      QCOMPARE(edit->height(),36);
      QVERIFY(!app.item("sendNowConnected")->isVisible());
      QVERIFY(body->property("readOnly").toBool());
      const auto status = (state == "held" || state == "interrupted") ? QString("Held for review") :
                          state == "subject-required" ? QString("Subject required") :
                          state == "blocked" ? QString("Not sent") : QString("rejected");
      QVERIFY(app.item("draftStatus")->property("text").toString().contains(status));
      closeAndRefresh();
      QTRY_VERIFY(preview().contains(status,Qt::CaseInsensitive));
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(dir + "/Pending-" + QString::fromLatin1(state) + ".png"));
      }
      app.item("liveList")->forceActiveFocus();
      QTest::keyClick(app.win,Qt::Key_Return);
      QTRY_VERIFY(body->isVisible() && edit->isVisible());
      QCOMPARE(edit->property("text").toString(),QString("Edit draft"));
      app.win->resize(640,480);
      QTRY_VERIFY(edit->mapToScene(QPointF(edit->width(),36)).x() <= 640);
      edit->forceActiveFocus(Qt::TabFocusReason);
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(dir + "/Edit-" + QString::fromLatin1(state) + ".png"));
      }
      QTest::keyClick(app.win,Qt::Key_Space);
      QTRY_VERIFY(body->hasActiveFocus() && !body->property("readOnly").toBool());
      QCOMPARE(body->property("text").toString(),QString("See attached"));
      QVERIFY(!QFileInfo::exists(app.dir.filePath("accepted")));
      app.win->resize(1440,1024);
      QTRY_VERIFY(app.item("sendConnected")->isEnabled());
      app.click("sendConnected");
      QVERIFY(app.item("draftStatus")->property("text").toString().contains("No file attached"));
      QVERIFY(!app.item("sendNowConnected")->isVisible());
      app.click("sendConnected");
      QTRY_VERIFY(app.item("sendNowConnected")->isVisible());
    }
    // An interrupted transport may have delivered. Only a receipt lookup is safe.
    QFile uncertain(app.dir.filePath("send-hold"));
    QVERIFY(uncertain.open(QIODevice::WriteOnly));
    QCOMPARE(uncertain.write("uncertain"), 9);
    uncertain.close();
    app.click("sendNowConnected");
    QTRY_COMPARE(editor->property("submission").toString(), QString("review"));
    closeAndRefresh();
    app.item("liveList")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(editor->property("submission").toString(), QString("uncertain"));
    auto *check = app.item("checkConnectedSend");
    QTRY_VERIFY(check->hasActiveFocus());
    QVERIFY(!app.item("undoConnectedSend")->isVisible());
    QVERIFY(!app.item("sendNowConnected")->isVisible());
    QVERIFY(body->property("readOnly").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("looked-up")) && !app.providers.busy());
    QCOMPARE(editor->property("submission").toString(), QString("uncertain"));
    QVERIFY(!QFileInfo::exists(app.dir.filePath("accepted")));
    QFile retired(app.dir.filePath("stale-pending"));
    QVERIFY(retired.open(QIODevice::WriteOnly));
    retired.close();
    app.click("checkConnectedSend");
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    QVERIFY(QFileInfo::exists(app.dir.filePath("accepted")));
    QTRY_VERIFY(app.item("moveToast")->property("text").toString().contains("already confirmed"));
    auto *pendingList = app.item("liveList");
    QTRY_VERIFY(!retired.exists() && !app.providers.busy() && pendingList->property("count").toInt() == 1);
    pendingList->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(pendingList->property("count").toInt(), 0);
    QVERIFY(!body->isVisible());
    QVERIFY(!app.providers.busy());
    openedAccount.clear();
    app.call("navigate", "provider:lab");
    QTRY_VERIFY(std::any_of(openedAccount.cbegin(),openedAccount.cend(),[](const auto &event) {
      return event.at(0).toString() == "headers" && event.at(1).toString() == "lab";
    }));
    QTRY_VERIFY(app.item("liveDrafts")->isEnabled() && !app.providers.busy());
    app.choose("liveDrafts");
    QTRY_VERIFY(app.win->property("connectedMail").value<QObject *>()->property("drafts").toBool() && !app.providers.busy());
    QFile conflict(app.dir.filePath("conflict"));
    QVERIFY(conflict.open(QIODevice::WriteOnly));
    conflict.close();
    app.call("compose", false);
    QTRY_VERIFY(body->isVisible());
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_X);
    app.click("saveDraft");
    QTRY_COMPARE(app.item("saveDraft")->property("text").toString(), QString("Save a copy"));
    QCOMPARE(body->property("text").toString(), QString("x"));
    app.click("saveDraft");
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy());
    QTRY_COMPARE(app.item("liveList")->property("count").toInt(), 1);
    QCOMPARE(app.ids(), sample);
    app.win->resize(1100,800);
    app.call("preferences");
    auto *prefs=app.win->findChild<QObject *>("preferencesSheet");
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(prefs && prefs->setProperty("page",6));
    QTRY_VERIFY(app.item("mailAlerts")->isVisible());
    auto *alert = visualChild(app.item("mailAlerts")->parentItem()->parentItem(),"alerts-lab");
    QVERIFY(alert);
    alert->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win,Qt::Key_Down);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("muted")) && !app.providers.busy());
    if (const auto dir=qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir+"/Prefs-Notifications.png"));
    }
    QVERIFY(prefs->setProperty("page",7));
    QTRY_VERIFY(app.item("writingFormat")->isVisible());
    auto *account=app.item("writingAccount");
    account->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win,Qt::Key_Down);
    QTRY_COMPARE(account->property("currentText").toString(),QString("lab"));
    app.item("templateText")->setProperty("text","Hello {{recipient}} from {{account}}");
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir+"/Prefs-Composing.png"));
    }
    app.item("saveWriting")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("writing")) && !app.providers.busy());
    prefs->setProperty("page",8);
    QTRY_COMPARE(account->property("currentText").toString(),QString("lab"));
    app.item("signatureText")->setProperty("text","Lab signature");
    if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      QVERIFY(app.win->grabWindow().save(dir+"/Prefs-Signatures.png"));
    }
    auto *saveWriting = app.item("saveWriting");
    QTRY_VERIFY(saveWriting->isVisible() && saveWriting->isEnabled());
    saveWriting->forceActiveFocus(Qt::TabFocusReason);
    QTRY_VERIFY(saveWriting->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("signed")) && !app.providers.busy());
    QTest::keyClick(app.win,Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("preferencesSheet") && !app.providers.busy());
    app.call("compose", false);
    QTRY_VERIFY(body->isVisible());
    QCOMPARE(body->property("text").toString(),QString("\n\nLab signature"));
    app.item("draftTo")->setProperty("text","Synthetic");
    QTRY_VERIFY(app.item("insertTemplate")->isVisible());
    app.item("insertTemplate")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win,Qt::Key_Space);
    QCOMPARE(body->property("text").toString(),QString("Hello Synthetic from lab\n\nLab signature"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void liveArchiveAccess_data() {
    QTest::addColumn<bool>("available");
    QTest::newRow("discovered") << true;
    QTest::newRow("hidden") << false;
  }
  void liveArchiveAccess() {
    QFETCH(bool, available);
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
write=false
generation=before
if test -e granted; then write=true; generation=after; fi
available=false
if test -e role; then available=true; fi
common='"account":"lab","writable":'"$write"',"generation":"'"$generation"'"'
case "$2" in
 status)
 help=null
 if test "$write" = true && test "$available" = false; then help='"show-all-mail"'; fi
 echo '{"provider":"imap","archiveHelp":'"$help"',"status":"connected",'"$common"'}' ;;
 discover-archive)
 test "$3" = lab && test "$4" = after && test ! -e checked || touch unexpected
 if test ! -e hidden; then touch role; fi
 touch checked ;;
 headers|browse)
 cat >/dev/null
 echo '{"status":"connected","offset":0,"total":2,'"$common"',"headers":[
 {'"$common"',"id":"1-1","sender":"Maya Chen","subject":"Winter field notes","received":1798454520,"inbox":true,"canArchive":'"$available"'},
 {'"$common"',"id":"1-2","sender":"Sam Rivera","subject":"Contact sheets","received":1798454520,"inbox":true,"canArchive":'"$available"'}]}' ;;
 desktop-read) cat >/dev/null; echo '{"text":"Here are the first proofs."}' ;;
 edit) touch unexpected; exit 1 ;;
 *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open());
    app.win->resize(800,1000);
    auto *list = app.item("liveList");
    QTRY_COMPARE(list->property("count").toInt(), 2);
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.item("liveBody")->property("text").toString(), "Here are the first proofs.");
    auto capture = [&](const QString &name) {
      if (const auto dir = qEnvironmentVariable("PLUNDER_ARCHIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(150);
        QVERIFY(app.win->grabWindow().save(dir + "/" + name + ".png"));
      }
    };
    auto *archive = app.item("liveArchive");
    auto *notice = app.item("liveProblem");
    QTRY_VERIFY(archive->isVisible() && archive->isEnabled());
    QCOMPARE(archive->width(), 36);
    QVERIFY(!notice->isVisible());
    QVERIFY(!app.item("archiveReason"));
    capture("archive-reader");
    const auto readerTop = archive->mapToScene({});
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_VERIFY(notice->isVisible() && notice->property("text").toString().contains("read-only"));
    QCOMPARE(archive->mapToScene({}), readerTop);
    capture("archive-toast");
    app.click("dismissFeedback");
    QTRY_VERIFY(!notice->isVisible());
    app.click("liveBack");
    QTRY_VERIFY(list->isVisible());
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QTRY_VERIFY(app.item("bulkArchive")->isVisible() && app.item("bulkArchive")->isEnabled());
    QVERIFY(!notice->isVisible());
    const auto listTop = list->mapToScene({});
    app.click("bulkArchive");
    QTRY_VERIFY(notice->isVisible());
    QCOMPARE(list->mapToScene({}), listTop);
    capture("archive-selection");
    app.click("dismissFeedback");
    QTRY_VERIFY(!notice->isVisible());
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_VERIFY(notice->isVisible() && notice->property("text").toString().contains("read-only"));
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "2 selected");
    app.click("dismissFeedback");
    QTRY_VERIFY(!notice->isVisible());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("unexpected")));
    if (!available) {
      QFile hidden(app.dir.filePath("hidden"));
      QVERIFY(hidden.open(QIODevice::WriteOnly));
    }
    // A grant in another window exposes an older cache without All Mail.
    QFile granted(app.dir.filePath("granted"));
    QVERIFY(granted.open(QIODevice::WriteOnly));
    granted.close();
    QTRY_VERIFY(!app.providers.busy());
    app.providers.serviceProgress(true, 0, false, false);
    app.providers.refresh();
    QTRY_VERIFY(app.providers.accounts().first().toMap()["writable"].toBool());
    QTRY_VERIFY(!app.item("bulkArchive")->isVisible());
    QTest::qWait(500);
    QVERIFY(!QFileInfo::exists(app.dir.filePath("checked")));
    app.providers.serviceProgress(false, 0, false, false);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("checked")));
    QTRY_VERIFY(!app.providers.busy());
    QTRY_VERIFY(!app.item("bulkArchive")->isVisible());
    auto *mail = app.win->property("connectedMail").value<QObject *>();
    QVERIFY(mail);
    QTRY_COMPARE(mail->property("current").toMap()["canArchive"].toBool(), available);
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.item("liveBody")->property("text").toString(), "Here are the first proofs.");
    QTRY_VERIFY(archive->isVisible() && archive->isEnabled());
    QVERIFY(!notice->isVisible());
    if (!available) {
      app.click("liveArchive");
      QTRY_VERIFY(notice->isVisible() && notice->property("text").toString().contains("All Mail"));
      capture("archive-missing");
      // A still-hidden role must not schedule another check on every refresh.
      app.click("dismissFeedback");
      QTRY_VERIFY(!notice->isVisible());
      QTest::qWait(500);
      QTRY_VERIFY(!app.providers.busy());
      QVERIFY(!notice->isVisible());
    } else {
      app.providers.serviceProgress(true, 40, false, false);
      QVERIFY(app.providers.syncing());
      QTRY_VERIFY(archive->isEnabled());
      capture("archive-enabled");
      app.click("liveBack");
      QTRY_VERIFY(list->isVisible());
      list->forceActiveFocus();
      QTest::keyClick(app.win, Qt::Key_Space);
      QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
      QTRY_VERIFY(mail->property("batchArchive").toBool());
      QTRY_VERIFY(app.item("bulkArchive")->isEnabled());
      capture("archive-bulk-enabled");
      app.providers.serviceProgress(false, 0, false, false);
    }
    QVERIFY(!QFileInfo::exists(app.dir.filePath("unexpected")));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void liveImapArchive_data() {
    QTest::addColumn<QString>("phase");
    for (const auto *phase : {"opened", "focused", "loading", "marking"})
      QTest::newRow(phase) << QString::fromLatin1(phase);
  }

  void liveImapArchive() {
    QFETCH(QString, phase);
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
 status) echo '{"account":"lab","provider":"imap","status":"connected","writable":true,"generation":"v1"}'
         echo '{"account":"two","provider":"imap","status":"connected","generation":"v2"}' ;;
 headers|browse)
 data=$(cat)
 unread=false; if test -e marking; then unread=true; fi
 if test -e archived; then id=arc123_42-7; inbox=false; folder=archive
 else id=42-7; inbox=true; folder=inbox; fi
 case "$data" in
  *'"folder":"'"$folder"'"'*) echo '{"account":"*","status":"local","offset":0,"total":1,"headers":[{"account":"lab","generation":"v1","id":"'"$id"'","sender":"Maya Chen","subject":"Archive proof","received":1,"writable":true,"inbox":'"$inbox"',"canArchive":true,"canTrash":true,"unread":'"$unread"'}]}' ;;
  *) echo '{"account":"*","status":"local","offset":0,"total":0,"headers":[]}' ;;
 esac ;;
 viewed) cat >/dev/null; touch saving
 while test -e marking; do sleep 0.03; done
 echo '{"generation":"v1","unread":0,"badges":{"inbox":0}}' ;;
 desktop-read) cat >/dev/null; touch fetched
 if test -e loading; then exec sleep 60; fi
 echo '{"text":"Synthetic archive body"}' ;;
 sync) cat >/dev/null; exec sleep 60 ;;
 edit)
 test "$3" = lab
 while test -e hold; do sleep 0.03; done
 case "$(cat)" in
  '{"action":"trash","generation":"v1","ids":["42-7"]}') touch rejected; exit 1 ;;
  '{"action":"archive","generation":"v1","ids":["42-7"]}') touch archived ;;
  '{"action":"inbox","generation":"v1","ids":["arc123_42-7"]}') mv archived restored ;;
  *) exit 1 ;;
 esac
 echo '{"updated":1,"generation":"v1"}' ;;
 *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QFile gate(app.dir.filePath(phase));
    QVERIFY(gate.open(QIODevice::WriteOnly));
    gate.close();
    QVERIFY(app.open());
    app.win->resize(1440,1024);
    auto *list = app.item("liveList");
    auto openMessage = [&] {
      QTRY_COMPARE(list->property("count").toInt(), 1);
      list->forceActiveFocus();
      QTest::keyClick(app.win, Qt::Key_Return);
      QTRY_COMPARE(app.item("liveBody")->property("text").toString(), "Synthetic archive body");
      QTRY_VERIFY(app.item("liveArchive")->isEnabled() && app.item("liveArchive")->isVisible());
    };
    // The initial header request owns the provider until its reply arrives.
    QTRY_VERIFY(list->property("count").toInt() == 1 && !app.providers.busy());
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    auto *first = visualChild(list, "providerRow-0");
    QVERIFY(first->property("outlined").toBool());
    QVERIFY(!first->property("selected").toBool());
    if (phase != "opened") {
      if (phase == "focused") {
        QTest::keyClick(app.win, Qt::Key_E);
      } else {
        QTest::keyClick(app.win, Qt::Key_Return);
        const auto started = phase == "loading" ? "fetched" : "saving";
        QTRY_VERIFY(QFile::exists(app.dir.filePath(started)));
        QVERIFY(app.providers.editBusy());
        auto *archive = app.item("liveArchive");
        QVERIFY(archive->isVisible() && archive->isEnabled());
        app.click("liveArchive");
      }
      QCOMPARE(list->property("count").toInt(), 0);
      QVERIFY(gate.remove());
      QTRY_VERIFY(QFile::exists(app.dir.filePath("archived")) && !app.providers.busy());
      if (phase == "focused") QVERIFY(!QFile::exists(app.dir.filePath("fetched")));
      return;
    }
    openMessage();
    QVERIFY(first->property("selected").toBool());
    QFile hold(app.dir.filePath("hold"));
    QVERIFY(hold.open(QIODevice::WriteOnly));
    hold.close();
    app.click("liveTrash");
    QCOMPARE(list->property("count").toInt(), 0);
    QVERIFY(app.providers.editBusy());
    QVERIFY(hold.remove());
    QTRY_VERIFY(QFile::exists(app.dir.filePath("rejected")));
    QTRY_VERIFY(list->property("count").toInt() == 1 && !app.providers.busy());
    QTRY_VERIFY(app.item("liveProblem")->property("text").toString().contains("not confirmed"));
    QVERIFY(app.providers.sync("lab", {{"account","lab"}}));
    openMessage();
    QVERIFY(app.providers.syncing());
    app.click("liveArchive");
    QCOMPARE(list->property("count").toInt(), 0);
    QTRY_VERIFY(QFile::exists(app.dir.filePath("archived")));
    QTRY_COMPARE(list->property("count").toInt(), 0);
    app.call("navigate", "live:archive");
    openMessage();
    QCOMPARE(app.item("liveArchive")->property("text").toString(), "Move to inbox");
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(list->property("count").toInt(), 0);
    QTRY_VERIFY(QFile::exists(app.dir.filePath("restored")));
    QTRY_COMPARE(list->property("count").toInt(), 0);
    QVERIFY(app.providers.syncing());
    app.providers.stopSync();
    QTRY_VERIFY(!app.providers.busy());
    app.call("navigate", "provider:*");
    openMessage();
  }

  void queuedArchives_data() {
    QTest::addColumn<bool>("duringSync");
    QTest::addColumn<bool>("split");
    QTest::newRow("rejected") << false << false;
    QTest::newRow("sync") << true << false;
    QTest::newRow("reader") << false << true;
    QTest::newRow("reader-sync") << true << true;
    QTest::newRow("mixed-edits") << false << true;
    QTest::newRow("ten-moves") << false << true;
    QTest::newRow("narrow-burst") << false << false;
    QTest::newRow("narrow-burst-sync") << true << false;
  }

  void queuedArchives() {
    QFETCH(bool, duringSync);
    QFETCH(bool, split);
    const bool mixed = QByteArray(QTest::currentDataTag()) == "mixed-edits";
    const bool narrowBurst = QByteArray(QTest::currentDataTag()).startsWith("narrow-burst");
    const bool burst = narrowBurst || mixed || QByteArray(QTest::currentDataTag()) == "ten-moves";
    Desktop app;
    if (burst) {
      if (mixed) {
        QFile marker(app.dir.filePath("mixed"));
        QVERIFY(marker.open(QIODevice::WriteOnly));
      }
      QFile mode(app.dir.filePath("burst"));
      QVERIFY(mode.open(QIODevice::WriteOnly));
    }
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"JS(#!/usr/bin/env node
const fs = require('node:fs')
process.chdir(process.env.PLUNDER_RUNTIME_DIR)
const [, , , command, account] = process.argv
const emit = value => console.log(JSON.stringify(value))
const rows = [['lab','same'], ['two','same'], ['lab','third'], ['two','last']]
  .map(([account,id]) => ({account,id,generation:account+'-v1',sender:'Sam Rivera',
    subject:id,received:1798454520,writable:true,inbox:true,canArchive:true,canTrash:true}))
const syncing = fs.existsSync('syncing')
if (syncing) rows.pop()
const burst = fs.existsSync('burst')
if (burst) {
  rows.length = 1
  for (let i=1; i<=10; i++) rows.push({...rows[0],id:'m'+i})
}
if (command === 'status') {
  for (const account of ['lab','two']) emit({account,generation:account+'-v1',status:'connected'})
} else if (command === 'browse') {
  fs.readFileSync(0)
  const headers = rows.filter(m => !fs.existsSync(m.account+'-'+m.id))
  if (fs.existsSync('incoming')) headers.unshift({...rows[0],id:'new'})
  emit({account,status:'local',offset:0,total:headers.length+(syncing ? 25 : 0),headers})
} else if (command === 'desktop-read') {
  const {generation,id} = JSON.parse(fs.readFileSync(0))
  if (generation !== account+'-v1') process.exit(1)
  fs.appendFileSync('reads',account+'-'+id+'\n')
  emit({text:account+'-'+id,files:fs.existsSync('mixed') ? [{part:1,name:'Draft.png',size:68}] : []})
} else if (command === 'preview-part') {
  const {generation,part} = JSON.parse(fs.readFileSync(0))
  emit({generation,part,png:'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='})
} else if (command === 'edit') {
  const {action,generation,ids,actions} = JSON.parse(fs.readFileSync(0))
  if (fs.existsSync('mixed')) {
    fs.appendFileSync('order',action+':'+ids.join(',')+':'+(actions??[]).join(',')+'\n')
    const done = () => fs.existsSync('hold-lab-same') ? setTimeout(done,20) : emit({generation,updated:ids.length})
    return done()
  }
  if (burst && ids[0] !== 'same') {
    fs.appendFileSync('order',ids.join(',')+'\n')
    for (const id of ids) fs.writeFileSync(account+'-'+id,'')
    emit({generation,updated:ids.length})
    process.exit(0)
  }
  if (generation !== account+'-v1' || ids.length !== 1) process.exit(1)
  const key = account+'-'+ids[0]
  if (action !== 'archive' && !(key === 'two-last' && action === 'trash')) process.exit(1)
  if (syncing && key === 'two-same' && !fs.existsSync('retried')) {
    fs.writeFileSync('retried','')
    console.error('Plunder service already running')
    process.exit(1)
  }
  fs.appendFileSync('order',key+'\n')
  if (!syncing && key === 'two-same') process.exit(1)
  const finish = () => {
    if (fs.existsSync('hold-'+key)) return setTimeout(finish, 20)
    fs.writeFileSync(key,'')
    emit({generation,updated:1})
  }
  finish()
} else process.exit(1)
)JS");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QFile first(app.dir.filePath("hold-lab-same")), third(app.dir.filePath("hold-lab-third"));
    QVERIFY(first.open(QIODevice::WriteOnly) && third.open(QIODevice::WriteOnly));
    first.close();
    third.close();
    if (duringSync) {
      QFile mode(app.dir.filePath("syncing"));
      QVERIFY(mode.open(QIODevice::WriteOnly));
    }
    QSignalSpy pages(&app.providers, &ProviderSetup::mailReady);
    QVERIFY(app.open());
    app.win->resize(split ? QSize(1440, 1024) : QSize(800, 1000));
    auto *list = app.item("liveList");
    const int size = burst ? 11 : duringSync ? 3 : 4;
    QTRY_VERIFY(list->hasActiveFocus() && list->property("count").toInt() == size);
    auto *live = app.win->property("connectedMail").value<QObject *>();
    QVariantList stale;
    for (const auto &reply : pages)
      if (reply[0] == "headers") stale = reply[3].toMap()["headers"].toList();
    QCOMPARE(stale.size(), size);
    pages.clear();
    if (duringSync) app.providers.serviceProgress(true, 1, false, false);
    auto logContents = [&](const QString &name) {
      QFile log(app.dir.filePath(name));
      return log.open(QIODevice::ReadOnly) ? log.readAll() : QByteArray{};
    };
    auto *initial = list->property("currentItem").value<QQuickItem *>();
    QVERIFY(initial && initial->property("outlined").toBool() && !initial->property("selected").toBool());
    auto *divider = initial->findChild<QQuickItem *>("rowDivider");
    QVERIFY(divider && !divider->isVisible());
    if (mixed) {
      const QStringList actions{"star", "read", "star", "unread", "unstar"};
      for (int i = 0; i < actions.size(); ++i) {
        QVERIFY(QMetaObject::invokeMethod(live, "read", Q_ARG(QVariant, i), Q_ARG(QVariant, false)));
        QTRY_COMPARE(live->property("body").toString(), i ? QString("lab-m%1").arg(i) : QString("lab-same"));
        QTRY_VERIFY(live->property("canEdit").toBool());
        QVERIFY(QMetaObject::invokeMethod(live, "edit", Q_ARG(QVariant, actions[i])));
      }
      QTRY_COMPARE(logContents("order"), QByteArray("star:same:\n"));
      // Attachment requests use the reader while the writer is still held.
      auto *preview = visualChild(app.win->contentItem(), "previewPart-1");
      QTRY_VERIFY(preview && preview->isVisible() && preview->isEnabled());
      preview->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_VERIFY(app.popupVisible("liveAttachmentPreview"));
      QTRY_COMPARE(app.item("attachmentThumbnail")->property("status").toInt(), 1);
      QTest::keyClick(app.win, Qt::Key_Escape);
      QTRY_VERIFY(!app.popupVisible("liveAttachmentPreview"));
      QVERIFY(first.remove());
      QTRY_COMPARE(logContents("order"), QByteArray("star:same:\nmixed:m1,m2,m3,m4:read,star,unread,unstar\n"));
      QTRY_VERIFY(headersReady(pages, "*") && !app.providers.busy());
      QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
      return;
    }
    if (burst) {
      auto *article = app.item("liveArticle");
      if (narrowBurst) {
        QTest::keyClick(app.win, Qt::Key_Return);
        QTRY_COMPARE(live->property("body").toString(), "lab-same");
        QTRY_VERIFY(article->hasActiveFocus());
      }
      QSignalSpy visibility(article, &QQuickItem::visibleChanged);
      QSignalSpy focus(article, &QQuickItem::activeFocusChanged);
      for (int i = 0; i < 10; ++i) {
        QTest::keyClick(app.win, Qt::Key_E);
        if (duringSync && i == 4) {
          app.providers.syncPage({{"account","*"},{"status","local"},{"total",size + 25},
                                  {"offset",0},{"headers",stale}});
          QCOMPARE(list->property("count").toInt(), size - 5);
        }
      }
      QCOMPARE(list->property("count").toInt(), 1);
      QTRY_COMPARE(live->property("body").toString(), "lab-m10");
      QTRY_COMPARE(logContents("order"), QByteArray("lab-same\n"));
      QVERIFY(first.remove());
      QTRY_COMPARE(logContents("order"), QByteArray("lab-same\nm1,m2,m3,m4,m5,m6,m7,m8,m9\n"));
      QTRY_VERIFY(headersReady(pages, "*") && !app.providers.editBusy());
      if (duringSync) app.providers.serviceProgress(false, 0, false, false);
      QCOMPARE(logContents("reads"), narrowBurst ? QByteArray("lab-same\nlab-m10\n") : QByteArray("lab-m10\n"));
      if (narrowBurst) {
        QCOMPARE(visibility.count(), 0);
        QCOMPARE(focus.count(), 0);
        QTest::keyClick(app.win, Qt::Key_Escape);
        QTRY_VERIFY(list->hasActiveFocus());
      }
      QCOMPARE(list->property("count").toInt(), 1);
      QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
      return;
    }
    for (int left = size - 1; left >= size - 3; --left) {
      QTest::keyClick(app.win, Qt::Key_E);
      QCOMPARE(list->property("count").toInt(), left);
      // Select immediately, but don't fetch skipped bodies while the write is held.
      QCOMPARE(live->property("messageOpen").toBool(), split && left > 0);
      if (!left) continue;
      auto *row = list->property("currentItem").value<QQuickItem *>();
      QVERIFY(row && row->property("outlined").toBool());
      QVERIFY(row->property("selected").toBool());
      if (split) {
        const auto next = stale.at(size - left).toMap();
        QCOMPARE(live->property("openedId"), next["id"]);
        QCOMPARE(live->property("openedAccount"), next["account"]);
      }
      if (left == size - 1) {
        if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty())
          QVERIFY(app.win->grabWindow().save(dir + (split ? "/neighbor-reader.png" : "/neighbor-list.png")));
      }
    }
    QTRY_COMPARE(logContents("order"), QByteArray("lab-same\n"));
    // The final selection renders while the first MOVE is still blocked.
    if (split && !duringSync) {
      QTRY_COMPARE(live->property("body").toString(), "two-last");
      QCOMPARE(logContents("reads"), QByteArray("two-last\n"));
    } else QVERIFY(logContents("reads").isEmpty());
    if (duringSync) {
      QCOMPARE(live->property("total").toInt(), 25);
      auto *range = app.item("liveRange");
      QVERIFY(range);
      QCOMPARE(range->property("text").toString(), "25 remaining");
      if (const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/archive-refill.png"));
      }
      auto incoming = stale.first().toMap();
      incoming["id"] = "new";
      stale.prepend(incoming);
      QFile arrival(app.dir.filePath("incoming"));
      QVERIFY(arrival.open(QIODevice::WriteOnly));
      arrival.close();
      QVariantMap page{{"account","*"},{"status","local"},{"total",29},{"offset",0},{"headers",stale}};
      app.providers.syncPage(page);
      QCOMPARE(list->property("count").toInt(), 1);
      QCOMPARE(range->property("text").toString(), "1–1 of 26");
      QVERIFY(first.remove());
      QTRY_COMPARE(logContents("order"), QByteArray("lab-same\ntwo-same\nlab-third\n"));
      QCOMPARE(list->property("count").toInt(), 1);
      QSignalSpy refreshed(&app.providers, &ProviderSetup::mailReady);
      QVERIFY(third.remove());
      QTRY_VERIFY(headersReady(refreshed, "*") && !app.providers.editBusy());
      QCOMPARE(logContents("reads"), split ? QByteArray("lab-new\n") : QByteArray());
      // A delayed page from the same sync must not undo confirmed writes.
      app.providers.syncPage(page);
      QCOMPARE(list->property("count").toInt(), 1);
      QCOMPARE(live->property("total").toInt(), 26);
      app.providers.serviceProgress(false, 0, false, false);
      QVERIFY(app.errors.isEmpty());
      return;
    }
    QVERIFY(first.remove());
    // The rejected second move returns without disturbing the next cursor.
    const QByteArray expected("lab-same\ntwo-same\nlab-third\n");
    QTRY_COMPARE(logContents("order"), expected);
    QCOMPARE(list->property("count").toInt(), 2);
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    QVERIFY(app.item("liveProblem")->property("text").toString().contains("not confirmed"));
    QVERIFY(third.remove());
    QTRY_VERIFY(headersReady(pages, "*") && !app.providers.busy());
    QTRY_VERIFY(app.item("liveProblem")->property("text").toString().contains("not confirmed"));
    QCOMPARE(list->property("count").toInt(), 2);
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    QCOMPARE(logContents("order"), expected);
    QCOMPARE(logContents("reads"), split ? QByteArray("two-last\n") : QByteArray());
    auto *last = list->property("currentItem").value<QQuickItem *>();
    QVERIFY(last && last->property("selected").toBool());
    // Removing the last row keeps the reader open on the preceding message.
    if (!split) {
      QTest::keyClick(app.win, Qt::Key_Return);
      QTRY_COMPARE(live->property("body").toString(), "two-last");
    }
    pages.clear();
    const auto *button = split ? "liveTrash" : "liveArchive";
    QTRY_VERIFY(app.item(button)->isVisible() && app.item(button)->isEnabled());
    app.click(button);
    QCOMPARE(list->property("currentIndex").toInt(), 0);
    QCOMPARE(live->property("openedId").toString(), "same");
    QTRY_COMPARE(live->property("body").toString(), "two-same");
    QTRY_VERIFY(headersReady(pages, "*") && !app.providers.busy());
    QCOMPARE(list->isVisible(), split);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void bulkMacros_data() {
    QTest::addColumn<QString>("outcome");
    QTest::newRow("stop") << QString("stop");
    QTest::newRow("failure") << QString("failure");
    QTest::newRow("success") << QString("success");
  }
  void bulkMacros() {
    QFETCH(QString, outcome);
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
 status) echo '{"account":"lab","status":"connected","generation":"v1","writable":true}' ;;
 headers|browse)
   cat >/dev/null
   printf '{"account":"lab","status":"connected","generation":"v1","offset":0,"total":17,"headers":['
   for i in $(seq 1 17); do
     if test "$i" != 1; then printf ','; fi
     printf '{"account":"lab","generation":"v1","id":"m%s","subject":"Studio proofs %s","sender":"Maya Chen","received":1798479000,"writable":true,"gmail":true,"inbox":true,"label":"Travel","wake":0}' "$i" "$i"
   done
   echo ']}' ;;
 manage) cat >/dev/null
   echo '{"generation":"v1","macros":[{"name":"Sort","source":"user","steps":["studio","star"]}]}' ;;
 edit)
   cat > "group-$3"
   echo x >> calls
   while test -e hold; do sleep 0.03; done
   if test -e fail; then
     echo '{"updated":1,"index":3}' >&2
     echo Stale >&2
     exit 1
   fi
   if grep -q '"ids":\["m17"\]' "group-$3"; then
     echo '{"updated":1,"generation":"v1"}'
   else
     echo '{"updated":16,"generation":"v1"}'
   fi ;;
 *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("light");
    QVERIFY(app.open());
    app.win->resize(1440,1024);
    auto *list = app.item("liveList");
    QTRY_VERIFY(list && list->hasActiveFocus() && list->property("count").toInt()==17);
    auto capture = [&](QString name) {
      if (outcome == "stop" && qEnvironmentVariableIsSet("PLUNDER_MACRO_CAPTURE")) {
        QTest::qWait(200);
        app.win->grabWindow().save(qEnvironmentVariable("PLUNDER_MACRO_CAPTURE") + "/" + name + ".png");
      }
    };
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QTRY_VERIFY(app.item("bulkMacros")->isVisible() && app.item("bulkMacros")->isEnabled());
    capture("Selection");
    app.click("bulkMacros");
    QTRY_VERIFY(app.popupVisible("macroSheet") && app.item("macroRun")->isEnabled());
    QCOMPARE(app.item("macroScope")->property("text").toString(), QString("lab · 17 selected"));
    QCOMPARE(app.item("macroMessages")->property("count").toInt(), 17);
    QFile calls(app.dir.filePath("calls"));
    QVERIFY(!calls.exists());
    capture("Review");
    QFile hold(app.dir.filePath("hold"));
    QVERIFY(hold.open(QIODevice::WriteOnly));
    hold.close();
    app.click("macroRun");
    QTRY_VERIFY(calls.exists() && app.item("stopBatch")->isVisible());
    QTRY_VERIFY(app.item("macroProgress")->isVisible());
    capture("Progress");
    if (outcome == "stop") app.click("stopBatch");
    if (outcome == "failure") {
      QFile fail(app.dir.filePath("fail"));
      QVERIFY(fail.open(QIODevice::WriteOnly));
    }
    QVERIFY(hold.remove());
    if (outcome == "success") {
      QTRY_COMPARE(app.item("liveProblem")->property("text").toString(), QString("Macro applied to 17 messages"));
      QTRY_VERIFY(!app.providers.busy());
      QVERIFY(calls.open(QIODevice::ReadOnly));
      QCOMPARE(calls.readAll(), QByteArray("x\nx\n"));
      return;
    }
    const QString expected = outcome == "stop" ? "Stopped after 16 of 17. Remaining messages were skipped." :
        "Macro stopped. Confirmed 1 of 17. Earlier steps may have completed. Sync before retrying.";
    QTRY_COMPARE(app.item("liveProblem")->property("text").toString(), expected);
    QVERIFY(calls.open(QIODevice::ReadOnly));
    QCOMPARE(calls.readAll(), QByteArray("x\n"));
    QFile group(app.dir.filePath("group-lab"));
    QVERIFY(group.open(QIODevice::ReadOnly));
    const auto run = QJsonDocument::fromJson(group.readAll()).object();
    QVERIFY(run["approvedProvider"].toBool());
    QVERIFY(!run.contains("batch"));
    QCOMPARE(run["ids"].toArray().size(), 16);
    const auto targets = run["targets"].toArray();
    QCOMPARE(targets.size(), 16);
    QCOMPARE(targets.last().toObject()["id"].toString(), QString("m16"));
    QCOMPARE(targets.first().toObject()["previousLabel"].toString(), QString("Travel"));
  }
  void liveBulk() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
 status) if test -e previous; then
            echo '{"account":"lab","status":"connected","generation":"v1","undo":{"batch":"previous","action":"unread","ids":["x","y","z"]}}'
         elif test -e undoable; then
            echo '{"account":"lab","status":"connected","generation":"v1","undo":{"batch":"'"$(cat group)"'","action":"inbox","ids":["same","b"]}}'
         else echo '{"account":"lab","status":"connected"}'; fi
         echo '{"account":"two","status":"connected"}' ;;
 headers|browse)
 data=$(cat)
 extra=
 case "$data" in
  *'"selection":true'*) extra=',{"account":"two","generation":"v2","id":"offpage","writable":true,"inbox":true,"gmail":true}' ;;
 esac
 echo '{"account":"*","status":"local","offset":0,"total":4,"headers":[
 {"account":"lab","generation":"v1","id":"same","sender":"Maya Chen","subject":"First proofs","received":1,"unread":true,"writable":true,"inbox":true,"gmail":true},
 {"account":"lab","generation":"v1","id":"b","sender":"Sam Rivera","subject":"Contact sheets","received":2,"writable":true,"inbox":true,"gmail":true},
 {"account":"two","generation":"v2","id":"same","sender":"Nora Ellis","subject":"Lunch tomorrow?","received":3,"writable":true,"inbox":true,"gmail":true}'"$extra"']}' ;;
 desktop-read) cat >/dev/null
 if test -e hold; then
   touch reading
   while test -e hold; do sleep 0.03; done
 fi
 echo '{"text":"Reading a different message"}' ;;
 edit)
 data=$(cat)
 if test -e previous; then
   test "$3" = lab
   test "$data" = '{"action":"unread","generation":"v1","ids":["x","y","z"],"undoBatch":"previous"}'
   mv previous undone
   echo '{"updated":3,"generation":"v1"}'
   exit 0
 fi
 case "$data" in
   *'"undoBatch":'*)
      test "$3" = lab
      test "$data" = '{"action":"inbox","generation":"v1","ids":["same","b"],"undoBatch":"'"$(cat group)"'"}'
      mv undoable reversed
      echo '{"updated":2,"generation":"v1"}'
      exit 0 ;;
 esac
 batch=$(printf '%s' "$data" | sed -n 's/.*"batch":"\([a-f0-9-]*\)".*/\1/p')
 test -n "$batch"
 if test "$3" = lab; then echo "$batch" > group; else test "$(cat group)" = "$batch"; fi
 data=$(printf '%s' "$data" | sed 's/"batch":"[a-f0-9-]*",//')
 echo "$3 $data" >> changes
 if test "$3" = lab; then
   test "$data" = '{"action":"archive","generation":"v1","ids":["same","b"]}'
   touch undoable
   echo '{"updated":1}' >&2
   if test -e slowbatch; then sleep 1; fi
   echo '{"updated":2,"generation":"v1"}'
 else
   echo Stale >&2; exit 1
 fi ;;
 *) touch unexpected; exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QFile previous(app.dir.filePath("previous"));
    QVERIFY(previous.open(QIODevice::WriteOnly));
    previous.close();
    app.theme.setChoice("light");
    QVERIFY(app.open());
    app.win->resize(1440,1024);
    auto *list=app.item("liveList");
    QTRY_VERIFY(list && list->hasActiveFocus() && list->property("count").toInt()==3);
    auto row = [list](int i) { return visualChild(list, QString("providerRow-%1").arg(i)); };
    QTRY_VERIFY(row(0) && row(1) && row(2));
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QVERIFY(row(0)->property("selected").toBool());
    QVERIFY(row(2)->property("selected").toBool());
    QTest::keyClick(app.win, Qt::Key_Up, Qt::ShiftModifier);
    QVERIFY(row(0)->property("selected").toBool());
    QVERIFY(!row(2)->property("selected").toBool());
    // Replace the range with one message, then add a distant row before
    // its body arrives. Cancelling the read must leave both rows checked.
    auto point = [&](int i) { return row(i)->mapToScene(row(i)->boundingRect().center()).toPoint(); };
    QFile hold(app.dir.filePath("hold"));
    QVERIFY(hold.open(QIODevice::WriteOnly));
    hold.close();
    QTest::mouseClick(app.win, Qt::LeftButton, {}, point(0));
    QTRY_VERIFY(QFile::exists(app.dir.filePath("reading")));
    QVERIFY(!row(1)->property("selected").toBool());
    QTest::mouseClick(app.win, Qt::LeftButton, Qt::ControlModifier, point(2));
    QVERIFY(row(0)->property("selected").toBool() && row(2)->property("selected").toBool());
    QVERIFY(!row(1)->property("selected").toBool());
    QVERIFY(hold.remove());
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(row(0)->property("selected").toBool() && row(2)->property("selected").toBool());
    // Select the page before the next body arrives, then change the selection.
    QTest::keyClick(app.win, Qt::Key_Escape);
    QVERIFY(QFile::remove(app.dir.filePath("reading")));
    QVERIFY(hold.open(QIODevice::WriteOnly));
    hold.close();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(QFile::exists(app.dir.filePath("reading")));
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QVERIFY(app.item("liveSelectPage")->property("all").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(!row(2)->property("selected").toBool());
    QVERIFY(hold.remove());
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(row(0)->property("selected").toBool() && row(1)->property("selected").toBool());
    QVERIFY(!row(2)->property("selected").toBool());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTest::keyClick(app.win, Qt::Key_Up);
    // A persisted read receipt for three other messages must not push the
    // inbox down when an unrelated message finishes loading.
    QTRY_COMPARE(app.item("liveBody")->property("text").toString(), "Reading a different message");
    QVERIFY(!app.item("bulkToastUndo")->isVisible());
    const auto top = [list] { return list->mapToScene(QPointF()).y(); };
    const auto beforeUndo = top();
    if (const auto dir=qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty())
      QVERIFY(app.win->grabWindow().save(dir+"/Main.png"));
    QVERIFY(!app.win->findChild<QQuickItem *>("undoBulk"));
    auto *search = app.item("liveSearch");
    search->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_A);
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QCOMPARE(search->property("selectedText").toString(), "a");
    QVERIFY(!app.item("liveSelectPage")->isVisible());
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_VERIFY(search->property("text").toString().isEmpty());
    QVERIFY(previous.exists());
    // Undo can finish a status request before the queued header reload starts.
    QSignalSpy refreshed(&app.providers, &ProviderSetup::mailReady);
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_VERIFY(!previous.exists() && headersReady(refreshed, "*") && !app.providers.busy());
    QTRY_COMPARE(top(), beforeUndo);
    list->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Down,Qt::ShiftModifier);
    QTRY_VERIFY(app.item("bulkArchive")->isVisible());
    app.win->setProperty("unified", true);
    app.win->setProperty("buttonClearance", 79);
    app.call("toggleSidebar");
    QTRY_VERIFY(app.item("liveMenu")->isVisible() && app.item("bulkArchive")->isVisible());
    app.call("toggleSidebar");
    app.win->setProperty("unified", false);
    QTest::keyClick(app.win,Qt::Key_Escape);
    QTRY_VERIFY(!app.item("bulkArchive")->isVisible());
    QTest::mouseClick(app.win,Qt::LeftButton,Qt::ControlModifier,list->mapToScene(QPointF(60,22)).toPoint());
    QTRY_VERIFY(app.item("bulkArchive")->isVisible());
    // Wait for the selection toolbar layout before resolving pointer targets.
    auto frame = [&] {
      QSignalSpy rendered(app.win, &QQuickWindow::frameSwapped);
      app.win->update();
      QTRY_VERIFY(!rendered.isEmpty());
    };
    frame();
    app.click("liveSelectPage");
    QTRY_VERIFY(app.item("liveSelectPage")->property("all").toBool());
    auto capture=[&](QString name) {
      if (const auto dir=qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(dir+"/"+name+".png"));
      }
    };
    for (int index=0;index<3;++index) {
      const auto name=QString("providerRow-%1").arg(index).toUtf8();
      auto *row=visualChild(app.win->contentItem(),name.constData());
      QVERIFY(row && row->property("selected").toBool());
      // A strong fill would hide the checkbox. The outline marks the cursor.
      QCOMPARE(row->property("color").value<QColor>(),
               QColor(app.theme.colors()["selection-quiet"].toString()));
      QCOMPARE(QQmlProperty(row, "border.width").read().toInt(),
               index == list->property("currentIndex").toInt() ? 2 : 0);
    }
    QVERIFY(list->hasActiveFocus());
    frame();
    capture("Bulk-Select");
    QVERIFY(app.item("selectMatches")->isVisible());
    app.item("selectMatches")->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(!app.providers.busy() && !app.item("selectMatches")->isVisible());
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "4 selected");
    QTest::keyClick(app.win, Qt::Key_Space);
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "3 selected");
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "4 selected");
    search->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(search->property("text").toString(), "e");
    search->setProperty("text", "");
    list->forceActiveFocus();
    frame();
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(list->property("count").toInt(), 0);
    QTRY_VERIFY2(app.item("liveProblem")->property("text").toString().contains("2 of 4"),
                 qPrintable(app.item("liveProblem")->property("text").toString()));
    auto *undo=app.item("bulkToastUndo");
    QTRY_VERIFY(undo->isVisible() && undo->isEnabled());
    QCOMPARE(undo->property("text").toString(),QString("Undo 2"));
    capture("Bulk-Progress");
    refreshed.clear();
    undo->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("reversed")) && headersReady(refreshed, "*") && !app.providers.busy());
    QTRY_VERIFY(!undo->isVisible() && list->property("count").toInt()==3);
    frame();
    QFile changes(app.dir.filePath("changes"));
    QVERIFY(changes.open(QIODevice::ReadOnly));
    QCOMPARE(changes.readAll(),QByteArray(R"(lab {"action":"archive","generation":"v1","ids":["same","b"]}
two {"action":"archive","generation":"v2","ids":["same","offpage"]}
)"));
    QVERIFY(!QFileInfo::exists(app.dir.filePath("unexpected")));
    app.win->resize(640,480);
    frame();
    list->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_A,Qt::ControlModifier);
    QTRY_VERIFY(app.item("bulkArchive")->isVisible());
    QCOMPARE(app.item("bulkArchive")->width(),36.);
    capture("Bulk-Small");
    QFile slowBatch(app.dir.filePath("slowbatch"));
    QVERIFY(slowBatch.open(QIODevice::WriteOnly));
    slowBatch.close();
    app.click("bulkArchive");
    QTRY_VERIFY(app.item("stopBatch")->isVisible());
    app.item("stopBatch")->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(!app.item("stopBatch")->isEnabled());
    QTRY_VERIFY(app.item("liveProblem")->property("text").toString().contains("Stopped after 2 of 3"));
    QCOMPARE(changes.readAll().count('\n'),1);
    app.win->resize(1440,1024);
    app.win->setProperty("readerPosition","bottom");
    QTRY_VERIFY(list->width() > 800);
    QTest::keyClick(app.win,Qt::Key_T,Qt::ControlModifier);
    QTRY_VERIFY(app.item("connectedTabs")->isVisible() && !app.providers.busy());
    app.call("navigate","live:stars");
    app.win->setProperty("readerPosition","right");
    QTRY_VERIFY(!app.providers.busy() && list->width()<400);
    capture("Connected-Tabs");
    QTest::keyClick(app.win,Qt::Key_Tab,Qt::ControlModifier);
    QTRY_COMPARE(app.win->property("activeView").toString(),QString("provider:*"));
    QTRY_VERIFY(!app.providers.busy() && list->width()>800);
    QFile layout(app.settingsPath);
    QVERIFY(layout.open(QIODevice::ReadOnly));
    const auto data=layout.readAll();
    QVERIFY(data.contains("live:stars") && !data.contains("same") && !data.contains("Maya"));
    {
      Desktop other;
      other.settingsPath=app.settingsPath;
      QVERIFY(QFile::copy(marker.fileName(),other.dir.filePath("readonly.sqlite")));
      QVERIFY(QFile::copy(runner.fileName(),other.dir.filePath("provider-test")));
      QVERIFY(other.open());
      QTRY_VERIFY(other.item("connectedTabs")->isVisible() && !other.providers.busy());
      QTRY_COMPARE(other.win->property("readerPosition").toString(),QString("bottom"));
      QTest::keyClick(other.win,Qt::Key_Tab,Qt::ControlModifier);
      QTRY_COMPARE(other.win->property("activeView").toString(),QString("live:stars"));
      QTRY_VERIFY(!other.providers.busy());
      QVERIFY2(other.errors.isEmpty(),qPrintable(other.errors.join('\n')));
    }
    app.win->requestActivate();
    QTRY_VERIFY(app.win->isActive());
    QTest::keyClick(app.win,Qt::Key_W,Qt::ShiftModifier|Qt::ControlModifier);
    QTRY_VERIFY(!app.item("connectedTabs")->isVisible() && !app.providers.busy());
    QVERIFY2(app.errors.isEmpty(),qPrintable(app.errors.join('\n')));
  }

  void persistentWriter() {
    QTemporaryDir profile;
    QFile runner(profile.filePath("writer"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
test "$2" = desktop-writer
echo x >> starts
while IFS= read -r frame; do
  case "$frame" in
    *'"method":"viewed"'*) echo '{"generation":"v1","unread":0,"badges":{"inbox":0}}' ;;
    *'"method":"flush-views"'*) echo x >> drains; echo '{"generation":"v1","more":false}' ;;
    *'"method":"local-label"'*) echo '{"generation":"v1","updated":1}' ;;
    *'"action":"trash"'*) echo Offline >&2; exit 1 ;;
    *'"method":"edit"'*) echo '{"generation":"v1","updated":1}' ;;
    *) exit 1 ;;
  esac
done
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    ProviderSetup provider(profile.path(), runner.fileName());
    QSignalSpy replies(&provider, &ProviderSetup::mailReady);
    QSignalSpy views(&provider, &ProviderSetup::viewSaved);
    for (const auto &id : {"m", "n"}) {
      QVERIFY(provider.markViewed("lab", "v1", id));
      QTRY_COMPARE(views.size(), 1);
      QCOMPARE(views.takeFirst().first().toString(), QString{});
    }
    QVERIFY(provider.edit("lab", {{"generation","v1"},{"ids",QVariantList{"m"}},{"action","unread"}}));
    QTRY_COMPARE(replies.size(), 1);
    QCOMPARE(replies.takeFirst().last().toString(), QString{});
    QTRY_VERIFY(QFileInfo::exists(profile.filePath("drains")) && !provider.writerBusy());
    QCOMPARE(QFileInfo(profile.filePath("drains")).size(), 2);
    QCOMPARE(QFileInfo(profile.filePath("starts")).size(), 2);
    for (const auto &action : {"star", "label", "trash", "read", "unstar"}) {
      const auto name = QString::fromLatin1(action);
      const QVariantMap change = name == "label"
          ? QVariantMap{{"generation","v1"},{"id","m"},{"label","Studio"}}
          : QVariantMap{{"generation","v1"},{"ids",QVariantList{"m"}},{"action",name}};
      QVERIFY(provider.edit("lab", change));
      QTRY_COMPARE(replies.size(), 1);
      QCOMPARE(replies.takeFirst().last().toString(), name == "trash" ? "offline" : "");
      QVERIFY(!provider.busy());
      if (name == "read") provider.closeReader();
    }
    QCOMPARE(QFileInfo(profile.filePath("starts")).size(), 6);
  }

  void persistentReader() {
    if (qEnvironmentVariableIsSet("PLUNDER_READER_PROBE")) return measureReader();
    QTemporaryDir profile;
    AppLock lock(profile.path(), [](auto finish) { finish(true); });
    Desktop app(ProviderSetup::ReaderMode::Persistent);
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
if test "$2" = status; then
  echo '{"account":"lab","generation":"v1","status":"connected"}'
  exit
fi
if test "$2" = desktop-writer; then
  while IFS= read -r frame; do
    case "$frame" in
      *'"method":"flush-views"'*) echo '{"generation":"v1","more":false}' ;;
      *'"account":"lab"'*'"generation":"v1","id":"m"'*'"method":"viewed"'*)
        if test -e viewed; then echo 'Authorization private-fixture' >&2; exit 1; fi
        touch viewed
        echo '{"generation":"v1","unread":0,"badges":{"inbox":0}}' ;;
      *) exit 1 ;;
    esac
  done
  exit
fi
test "$2" = desktop-reader
echo x >> starts
while IFS= read -r frame; do
  case "$frame" in
    *'"method":"headers"'*|*'"method":"browse"'*)
      echo '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":1,"headers":[{"account":"lab","generation":"v1","id":"m","sender":"Lab","subject":"First","unread":true,"received":1}]}' ;;
    *'"id":"slow"'*) echo '{"receivedBytes":8192}' >&2; exec sleep 30 ;;
    *'"id":"lost"'*) printf 'partial'; exit 1 ;;
    *'"generation":"v1","id":"m"'*)
      printf '{"text":"Reused'
      sleep 0.02
      echo ' reader"}' ;;
    *) exit 1 ;;
  esac
done
echo x >> retired
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open(false, nullptr, false, &lock));
    auto *list = app.item("liveList");
    QTRY_VERIFY(list && list->hasActiveFocus() && !app.providers.busy());
    const auto starts = [&] { return QFileInfo(app.dir.filePath("starts")).size(); };
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    const auto unread = [&] {
      return visualChild(list, "providerRow-0")->property("message").value<QJSValue>().property("unread");
    };
    QTRY_VERIFY(unread().toBool());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("viewed")));
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.item("liveBody")->property("text").toString(), "Reused reader");
    QCOMPARE(starts(), 2);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("viewed")) && !app.providers.busy());
    QVERIFY(unread().isBool() && !unread().toBool());
    QCOMPARE(app.providers.accounts().first().toMap()["inboxUnread"].toInt(), 0);
    QVERIFY(lock.lock());
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("retired")));
    lock.unlock();
    QTRY_VERIFY(list->hasActiveFocus() && !app.providers.busy() && starts() == 4);
    QSignalSpy replies(&app.providers, &ProviderSetup::mailReady);
    QSignalSpy progress(&app.providers, &ProviderSetup::progress);
    QVERIFY(app.providers.mail("read", "lab", "slow", "v1"));
    QTRY_VERIFY(!progress.isEmpty());
    app.providers.cancel();
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(replies.isEmpty());
    QVERIFY(app.providers.mail("read", "lab", "lost", "v1"));
    QTRY_COMPARE(replies.size(), 1);
    QVERIFY(!replies.first().at(4).toString().isEmpty());
    QVERIFY(replies.first().at(3).toMap().isEmpty());
    QVERIFY(app.providers.mail("read", "lab", "m", "v1"));
    QTRY_COMPARE(replies.size(), 2);
    QCOMPARE(replies.last().at(3).toMap().value("text").toString(), "Reused reader");
    QCOMPARE(starts(), 8);
    app.theme.setChoice("tokyo-night");
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    auto *notice = app.item("liveProblem");
    QTRY_VERIFY(notice->isVisible());
    QCOMPARE(notice->property("text").toString(),
             QStringLiteral("Couldn’t mark the message as read. Check the account’s edit access."));
    QVERIFY(unread().toBool());
    QVERIFY(list->hasActiveFocus());
    const auto captures = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE");
    if (!captures.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(captures + "/Read-Error.png"));
    }
    app.click("dismissFeedback");
    QTRY_VERIFY(!notice->isVisible());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void automaticTraySync() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
  status)
    next=0
    if test -e checked; then next=4102444800; fi
    echo '{"account":"lab","generation":"v1","status":"connected","policy":{"mode":"poll"},"nextSync":'"$next"'}'
    echo '{"account":"other","generation":"v1","status":"connected","policy":{"mode":"manual"},"nextSync":null,"scheduled":true}' ;;
  poll) test -z "${3-}"; touch checked ;;
  *) touch unexpected; exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open(false, nullptr, true));
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("checked")) && !app.providers.busy());
    QVERIFY(!app.win->isVisible());
    app.providers.poll({}, true);
    QVERIFY(!app.providers.syncing());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("unexpected")));
    auto *backend = app.win->findChild<QObject *>("mailbox");
    QVERIFY(backend);
    QVERIFY(backend->setProperty("background_mail", QStringLiteral(R"({"run":2,"running":true,"page":1,"headers":7,"generation":"v1","checked":7,"estimate":200,"minutes":2})")));
    QTRY_VERIFY(app.providers.syncing());
    QCOMPARE(app.providers.checkedHeaders(), 7);
    QCOMPARE(app.item("liveProgress")->property("text").toString(),
             QString("lab · Checked 7 of about 200 headers · about 2 min left"));
    QVERIFY(backend->setProperty("background_mail", QStringLiteral(R"({"run":2,"failed":false})")));
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void sampleListWheel() {
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(1024, 768);
    auto *list = app.item("conversations");
    QTRY_VERIFY(list && list->hasActiveFocus());
    // Wait for the sidebar to collapse before choosing the wheel target.
    QTRY_COMPARE(list->mapToScene({}).x(), 4);
    QTRY_VERIFY(list->property("contentHeight").toReal() > list->height() + 100);
    const auto point = list->mapToScene(list->boundingRect().center());
    const auto id = app.current("id");
    QTest::wheelEvent(app.win, point, {0, -8}, {0, -4}, Qt::NoModifier, Qt::ScrollBegin);
    QTest::wheelEvent(app.win, point, {0, -144}, {0, -72}, Qt::NoModifier, Qt::ScrollUpdate);
    QCOMPARE(list->property("contentY").toReal() - list->property("originY").toReal(), 76);
    QTest::wheelEvent(app.win, point, {0, 240}, {0, 120}, Qt::NoModifier, Qt::ScrollUpdate);
    QTRY_VERIFY(list->property("atYBeginning").toBool());
    QCOMPARE(app.current("id"), id);
    QVERIFY(list->hasActiveFocus());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void messageListWheel() {
    Desktop app;
    QVERIFY(QFile(app.dir.filePath("readonly.sqlite")).open(QIODevice::WriteOnly));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
  status) echo '{"account":"lab","generation":"v1","status":"connected"}' ;;
  headers|browse)
    if test -e hold; then
      touch waiting
      while test -e hold; do sleep 0.02; done
    fi
    test ! -e fail || exit 1
    first=1
    if test -e arrival; then first=0; fi
    printf '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":%s,"headers":[' "$((41-first))"
    for id in $(seq "$first" 40); do
      test "$id" = "$first" || printf ','
      printf '{"account":"lab","generation":"v1","id":"mail-%s","sender":"Studio","subject":"Issue %s","received":1798479000}' "$id" "$id"
    done
    echo ']}' ;;
  *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open());
    auto *list = app.item("liveList");
    QTRY_VERIFY(list && list->hasActiveFocus() && list->property("count").toInt() == 40);
    const auto point = list->mapToScene(list->boundingRect().center());
    const auto y = [list] {
      return list->property("contentY").toReal() - list->property("originY").toReal();
    };
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    const auto rowHeight = visualChild(list, "providerRow-0")->height();
    // Ordinary wheel steps while idle, then again during a blocked reload.
    QTest::wheelEvent(app.win, point, {0, -240});
    QTRY_VERIFY(y() > 0 && !list->property("moving").toBool());
    const auto idle = y();
    app.providers.serviceProgress(true, 10, false, false);
    QFile hold(app.dir.filePath("hold"));
    QVERIFY(hold.open(QIODevice::WriteOnly));
    hold.close();
    auto *live = app.win->property("connectedMail").value<QObject *>();
    QVERIFY(live && QMetaObject::invokeMethod(live, "committedPage"));
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("waiting")));
    QSignalSpy refreshed(&app.providers, &ProviderSetup::mailReady);
    QTest::wheelEvent(app.win, point, {0, -240});
    QTRY_VERIFY(y() > idle && !list->property("moving").toBool());
    const auto before = y();
    // Precise wheels can report both pixels and a much smaller angle.
    const auto scroll = [&](int pixels, Qt::ScrollPhase phase) {
      QTest::wheelEvent(app.win, point, {0, pixels / 3}, {0, pixels}, Qt::NoModifier, phase);
    };
    scroll(-12, Qt::ScrollBegin);
    scroll(-72, Qt::ScrollUpdate);
    QCOMPARE(y(), before + 84);
    QVERIFY(hold.remove());
    QTRY_VERIFY(headersReady(refreshed, "lab"));
    QCOMPARE(y(), before + 84);
    scroll(-24, Qt::ScrollMomentum);
    QCOMPARE(y(), before + 108);
    scroll(15, Qt::ScrollBegin);
    QTest::wheelEvent(app.win, point, {0, 1}, {}, Qt::NoModifier, Qt::ScrollEnd);
    const auto offset = before + 93;
    QCOMPARE(y(), offset);

    // A new first row should move the cursor and viewport together, keeping
    // the same partially visible message at the top.
    refreshed.clear();
    QVERIFY(QFile(app.dir.filePath("arrival")).open(QIODevice::WriteOnly));
    app.providers.serviceProgress(false, 11, false, true);
    QTRY_VERIFY(headersReady(refreshed, "lab"));
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    QCOMPARE(y(), offset + rowHeight);
    QVERIFY(list->hasActiveFocus());

    refreshed.clear();
    QVERIFY(QFile(app.dir.filePath("fail")).open(QIODevice::WriteOnly));
    app.providers.refresh();
    QTRY_VERIFY(!refreshed.isEmpty());
    QVERIFY(!refreshed.first().at(4).toString().isEmpty());
    QCOMPARE(y(), offset + rowHeight);
    QTest::keyClick(app.win, Qt::Key_Up, Qt::ShiftModifier);
    QTRY_COMPARE(list->property("currentIndex").toInt(), 0);
    QTRY_VERIFY(list->property("atYBeginning").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void progressiveSync() {
    HeldCheck held;
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
page() {
  rows=
  SEP=
  count=0
  for id in 3 2 1; do
    if test -e "committed-$id"; then
      rows="$rows$SEP"'{"account":"lab","generation":"v1","id":"mail-'"$id"'","sender":"Studio","subject":"Issue '"$id"'","received":'"$((1798479000+id))"',"unread":true}'
      SEP=,
      count=$((count+1))
    fi
  done
  echo '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":'"$count"',"headers":['"$rows"']}'
}
commit_page() {
  touch "committed-$1"
  page
  echo '{"generation":"v1","headers":1,"checked":520,"estimate":1200,"minutes":4,"arrivals":0}'
}
case "$2" in
  status)
    next=0
    if test -e committed-1; then next=4102444800; fi
    echo '{"account":"lab","generation":"v1","status":"connected","nextSync":'"$next"',"policy":{"mode":"poll"},"scheduled":true}' ;;
  draft)
    test "$4" = --local
    input=$(cat)
    id=$(printf '%s' "$input" | sed -n 's/.*"id":"\([a-f0-9-]*\)".*/\1/p')
    case "$input" in
      *'"action":"checkpoint"'*)
        touch checkpoint
        while test ! -e release-checkpoint; do sleep 0.05; done
        exit 1 ;;
      *'"action":"save"'*)
        printf '%s' "$input" > saved
        echo '{"id":"'"$id"'","revision":1}' ;;
      *) exit 1 ;;
    esac ;;
  viewed) cat >> viewed; echo '{"generation":"v1","unread":0,"badges":{"inbox":0}}' ;;
  headers) page ;;
  browse)
    case "$(cat)" in *'"folder":"all"'*|*'"folder":"inbox"'*) page; exit ;; esac
    echo '{"account":"*","status":"local","offset":0,"total":1,"headers":[{"account":"lab","generation":"v1","id":"other","sender":"Studio","subject":"Starred","received":1798479000}]}' ;;
  poll)
    test "$3" = --desktop
    test "$(cat)" = '{"account":"lab","folder":"inbox","offset":0,"query":"","unread":false}'
    commit_page 1
    while test ! -e next; do sleep 0.05; done
    commit_page 2
    while test ! -e finish; do sleep 0.05; done ;;
  tick)
    test "$3" = --desktop
    cat >/dev/null
    commit_page 3
    exec sleep 15 ;;
  desktop-read)
    touch fetched
    case "$(cat)" in
      *mail-1*) echo '{"text":"First issue"}' ;;
      *other*) echo '{"text":"Starred issue"}' ;;
      *mail-2*)
        echo '{"receivedBytes":8192}' >&2
        while test ! -e allow-body; do sleep 0.05; done
        echo '{"text":"Second issue"}' ;;
      *) exit 1 ;;
    esac ;;
  *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open());
    auto *list = app.item("liveList");
    auto *live = app.win->property("connectedMail").value<QObject *>();
    QVERIFY(list && live);
    QTRY_VERIFY(list->hasActiveFocus());
    // The first pages arrive automatically while the inbox is open.
    QTRY_COMPARE(list->property("count").toInt(), 1);
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    QVERIFY(app.providers.syncing() && app.item("liveStopSync")->isVisible());
    QCOMPARE(list->property("currentIndex").toInt(), 0);
    // A blocked release feed must not take the provider or mail queue.
    auto *updates = app.win->property("updates").value<QObject *>();
    QVERIFY(updates);
    updates->setProperty("backend", QVariant::fromValue(&held));
    QVERIFY(QMetaObject::invokeMethod(updates, "check", Q_ARG(QVariant, true)));
    QCOMPARE(held.requests, 1);
    QVERIFY(!app.win->property("canRestartForUpdate").toBool());
    const auto capture = [&](const QString &name) {
      const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE");
      if (!dir.isEmpty()) {
        QTest::qWait(150);
        QVERIFY(app.win->grabWindow().save(dir + "/" + name + ".png"));
      }
    };
    app.win->setProperty("unified", true);
    app.win->setProperty("buttonClearance", 79);
    app.win->resize(1120, 768);
    QTRY_VERIFY(app.item("dockToggle")->isVisible());
    app.click("dockToggle");
    QTRY_VERIFY(app.item("liveMenu")->isVisible());
    QTRY_VERIFY(app.item("liveMenu")->mapToScene({}).x() >= 79);
    QVERIFY(app.item("liveStopSync")->isVisible());
    QCOMPARE(list->property("currentIndex").toInt(), 0);
    app.click("liveMenu");
    QTRY_VERIFY(app.win->property("wide").toBool());
    app.win->setProperty("unified", false);
    app.win->resize(1440, 1024);
    capture("Sync-First");
    auto *commands = app.win->property("commands").value<QObject *>();
    QVERIFY(QMetaObject::invokeMethod(commands, "restore", Q_ARG(QVariant, 1), Q_ARG(QVariant, false)));
    QTest::keyClick(app.win, Qt::Key_X);
    QTRY_VERIFY(live->property("selecting").toBool());
    QVERIFY(!commands->property("trash").value<QObject *>()->property("enabled").toBool());
    QTest::keyClick(app.win, Qt::Key_X);
    QTRY_VERIFY(!live->property("selecting").toBool());
    QTest::keyClick(app.win, Qt::Key_C);
    QVERIFY(QMetaObject::invokeMethod(commands, "restore", Q_ARG(QVariant, 0), Q_ARG(QVariant, false)));
    QTRY_VERIFY(app.item("draftTo")->hasActiveFocus());
    QVERIFY(app.providers.syncing());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("draftEditor") && !app.providers.foregroundBusy());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("fetched")));
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(live->property("body").toString(), "First issue");
    QVERIFY(app.providers.syncing());
    QTRY_COMPARE(visualChild(list, "providerRow-0")->property("message").value<QJSValue>().property("unread").toVariant(), QVariant(false));
    QVERIFY(!QFileInfo::exists(app.dir.filePath("viewed")));
    QVERIFY(updates->property("busy").toBool());
    emit held.update_result(2, {});
    QTRY_VERIFY(updates->property("failed").toBool());
    QCOMPARE(live->property("body").toString(), "First issue");
    QVERIFY(app.providers.syncing());
    capture("Sync-Reading");
    QTest::keyClick(app.win, Qt::Key_R, Qt::ControlModifier);
    auto *body = app.item("draftBody");
    QTRY_VERIFY(body->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_J);
    QTest::keyClick(app.win, Qt::Key_K);
    QTest::keyClick(app.win, Qt::Key_Left);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("checkpoint")));
    QCOMPARE(app.item("minimizeDraft")->width(), 36.);
    capture("Sync-Reply");
    app.click("minimizeDraft");
    QTRY_VERIFY(app.item("resumeDraft")->isVisible() && list->hasActiveFocus());
    QVERIFY(!app.item("liveReply")->isEnabled());
    QFile release(app.dir.filePath("release-checkpoint"));
    QVERIFY(release.open(QIODevice::WriteOnly));
    release.close();
    QTRY_VERIFY(!app.providers.foregroundBusy());
    QTRY_VERIFY(app.win->findChild<QObject *>("draftEditor")->property("saveFailed").toBool());
    capture("Sync-Minimized");
    QFile next(app.dir.filePath("next"));
    QVERIFY(next.open(QIODevice::WriteOnly));
    next.close();
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    QVERIFY(app.providers.syncing());
    QCOMPARE(live->property("body").toString(), "First issue");
    app.win->resize(800, 1000);
    QTRY_VERIFY(!list->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->isVisible() && list->width() > 700);
    capture("Sync-List");
    QTest::keyClick(app.win, Qt::Key_Up, Qt::ShiftModifier);
    QTRY_VERIFY(visualChild(list, "providerRow-0")->property("selected").toBool());
    QVERIFY(visualChild(list, "providerRow-1")->property("selected").toBool());
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QVERIFY(!visualChild(list, "providerRow-0")->property("selected").toBool());
    app.item("bulkDone")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QVERIFY(list->hasActiveFocus());
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "2 selected");
    QVERIFY(app.providers.syncing());
    QTest::keyClick(app.win, Qt::Key_Escape);
    app.call("navigate", "live:stars");
    QTRY_COMPARE(list->property("count").toInt(), 1);
    QTRY_VERIFY(list->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(live->property("body").toString(), "Starred issue");
    QVERIFY(app.providers.syncing());
    capture("Sync-Consult");
    QTest::keyClick(app.win, Qt::Key_N, Qt::ControlModifier);
    QTRY_VERIFY(body->hasActiveFocus());
    QCOMPARE(body->property("text").toString(), "jk");
    QCOMPARE(body->property("cursorPosition").toInt(), 1);
    QCOMPARE(app.item("draftSubject")->property("text").toString(), "Re: Issue 1");
    QVERIFY(app.item("draftStatus")->property("text").toString().contains("Couldn’t save"));
    QTest::keyClick(app.win, Qt::Key_A);
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QCOMPARE(body->property("text").toString(), "jk");
    QTest::keyClick(app.win, Qt::Key_S, Qt::ControlModifier);
    QTRY_VERIFY(!app.popupVisible("draftEditor") && !app.providers.foregroundBusy());
    QVERIFY(app.providers.syncing());
    QFile saved(app.dir.filePath("saved"));
    QVERIFY(saved.open(QIODevice::ReadOnly));
    const auto content = QJsonDocument::fromJson(saved.readAll()).object()["content"].toObject();
    QCOMPARE(content["body"].toString(), "jk\n\n> First issue");
    app.call("navigate", "provider:lab");
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QTRY_VERIFY(list->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Down);
    // Status can finish one event loop turn before the list reload starts.
    QSignalSpy refreshed(&app.providers, &ProviderSetup::mailReady);
    QFile finish(app.dir.filePath("finish"));
    QVERIFY(finish.open(QIODevice::WriteOnly));
    finish.close();
    QTRY_VERIFY(headersReady(refreshed, "lab"));
    QFile views(app.dir.filePath("viewed"));
    QTRY_VERIFY(views.exists() && !app.providers.busy() && list->hasActiveFocus());
    QVERIFY(views.open(QIODevice::ReadOnly));
    QCOMPARE(views.readAll(), QByteArray(R"({"generation":"v1","id":"mail-1"})"));
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    app.win->resize(1440, 1024);
    QTRY_VERIFY(list->width() < 400);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(live->property("openedId").toString(), "mail-1");
    QTRY_COMPARE(live->property("body").toString(), "First issue");
    app.providers.poll({}, true);
    QVERIFY(!app.providers.syncing());
    app.providers.poll({{"account","lab"},{"folder","all"},{"offset",0},{"query",""},{"unread",false}});
    QTRY_COMPARE(list->property("count").toInt(), 3);
    QVERIFY(app.providers.syncing());
    QCOMPARE(list->property("currentIndex").toInt(), 2);
    QCOMPARE(live->property("body").toString(), "First issue");
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Up);
    auto *progress = app.item("liveProgress");
    QTRY_COMPARE(progress->property("text").toString(), "Downloaded 8 KiB");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.providers.foregroundBusy() && app.providers.syncing());
    QTRY_COMPARE(progress->property("text").toString(), "lab · Checked 520 of about 1200 headers · about 4 min left");
    QCOMPARE(progress->width(), 36);
    QCOMPARE(progress->height(), 36);
    QTest::mouseMove(app.win, progress->mapToScene(progress->boundingRect().center()).toPoint());
    QTRY_VERIFY(progress->property("hovered").toBool());
    if (!qEnvironmentVariableIsEmpty("PLUNDER_LIVE_CAPTURE")) {
      QTest::qWait(750);
      capture("Gmail-progress");
    }
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(progress->property("text").toString(), "Downloaded 8 KiB");
    refreshed.clear();
    app.click("liveStopSync");
    QTRY_VERIFY(!app.providers.syncing() && app.providers.foregroundBusy());
    QCOMPARE(progress->property("text").toString(), "Downloaded 8 KiB");
    QFile allowBody(app.dir.filePath("allow-body"));
    QVERIFY(allowBody.open(QIODevice::WriteOnly));
    allowBody.close();
    QTRY_COMPARE(live->property("body").toString(), "Second issue");
    QTRY_VERIFY(headersReady(refreshed, "lab"));
    QTRY_VERIFY(!app.providers.busy() && !app.item("liveStopSync")->isVisible());
    QCOMPARE(list->property("count").toInt(), 3);
    QCOMPARE(live->property("openedId").toString(), "mail-2");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void liveMailboxImageIsolation() {
    QTemporaryDir profile;
    AppLock lock(profile.path(), [](auto finish) { finish(true); });
    Desktop app;
    if (qEnvironmentVariableIsSet("PLUNDER_REQUIRE_WEBENGINE"))
      QVERIFY2(app.providers.imageSupport(), "CI requires sandboxed Qt WebEngine Quick");
    else if (!app.providers.imageSupport())
      QSKIP("Requires sandboxed Qt WebEngine Quick");
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QVERIFY(writeImageResponse(app.dir));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
version=v1
test ! -e replaced || version=v2
case "$2" in
 status)
   echo '{"account":"lab","status":"connected","policy":{"mode":"poll"},"generation":"'"$version"'"}'
   echo '{"account":"two","status":"connected","generation":"v1"}' ;;
 tick)
   test "$3" = --desktop
   cat >/dev/null
   echo '{"account":"*","status":"local","offset":0,"total":2,"headers":[{"account":"two","generation":"v1","id":"remote-1","subject":"Two","sender":"Two","received":3},{"account":"lab","generation":"v1","id":"remote-1","subject":"One","sender":"Lab","received":2}]}'
   while test ! -e displace; do sleep 0.05; done
   printf '{"account":"*","status":"local","offset":0,"total":52,"headers":['
   for i in $(seq 1 50); do
     test "$i" = 1 || printf ','
     printf '{"account":"two","generation":"v1","id":"new-%s","subject":"Arrival","sender":"Two","received":4}' "$i"
   done
   echo ']}'
   while test ! -e finish; do sleep 0.05; done ;;
 browse|headers)
   test "$3" = '*'
   data=$(cat)
   offset=0
   total=2
   if test -e removed; then
     echo '{"account":"*","status":"local","offset":0,"total":1,"headers":[{"account":"two","generation":"v1","id":"remote-1","subject":"Two","sender":"Two","received":1}]}'
     exit
   fi
   if test -e finish; then
     case "$data" in
       *'"anchor":{"account":"lab","generation":"v1","id":"remote-1"}'*) offset=50; total=52 ;;
       *) exit 1 ;;
     esac
   fi
   echo '{"account":"*","status":"local","offset":'"$offset"',"total":'"$total"',"headers":[{"account":"lab","generation":"'"$version"'","id":"remote-1","subject":"One","sender":"Lab","received":2},{"account":"two","generation":"v1","id":"remote-1","subject":"Two","sender":"Two","received":1}]}' ;;
 desktop-read)
   test "$3" = lab || version=v1
   test "$(cat)" = '{"generation":"'"$version"'","id":"remote-1"}'
   if test "$3-$version" = lab-v1 && test -e saved; then cat image-response; exit; fi
   echo '{"text":"'"$3-$version"'","document":"<h1>'"$3-$version"'</h1>","html":true,"imageCount":2}' ;;
 desktop-images)
   echo "$3 $(cat)" >> requests
   test "$3-$version" = lab-v1
   cat image-response
   # Leave a valid response in the pipe until cancellation kills this process.
   if test -e delay; then touch waiting; exec sleep 15; fi
   touch saved ;;
 *) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open(false, nullptr, false, &lock));
    auto *list = app.item("liveList");
    auto *body = app.item("liveBody");
    const auto web = [&] { return visualChild(app.win->contentItem(), "mailWebView"); };
    const auto blocked = [&](const QString &text) {
      QTRY_COMPARE(body->property("text").toString(), text);
      QTRY_VERIFY(web() && web()->property("ready").toBool() && !app.providers.busy());
      QVERIFY(visualChild(app.win->contentItem(), "showImagesOnce"));
      QVERIFY(!hasFixtureImage(app.win));
      QVERIFY(!QFileInfo::exists(app.dir.filePath("requests")));
    };
    const auto openFirst = [&] {
      QTRY_VERIFY(list->hasActiveFocus() && !app.providers.busy());
      QTRY_COMPARE(list->property("count").toInt(), 2);
      QTest::keyClick(app.win, Qt::Key_Return);
    };
    const auto approve = [&] {
      app.click("showImagesOnce");
      QFile requests(app.dir.filePath("requests"));
      QTRY_VERIFY(requests.exists());
      QTRY_VERIFY(requests.size() > 0);
      QVERIFY(requests.open(QIODevice::ReadOnly));
      const auto line = requests.readAll().trimmed();
      QVERIFY(line.startsWith("lab "));
      const auto data = QJsonDocument::fromJson(line.mid(4)).object();
      QCOMPARE(data["generation"].toString(), "v1");
      QCOMPARE(data["id"].toString(), "remote-1");
      QVERIFY(data["once"].toBool());
      QVERIFY(requests.remove());
    };
    // Probe the old URL directly through the same off-the-record profile.
    const auto denied = [&](const QUrl &url) {
      QQmlComponent component(&app.engine, QUrl("qrc:/web/MailWebView.qml"));
      QScopedPointer<QObject> probe(component.createWithInitialProperties({
          {"profile", QVariant::fromValue(app.providers.htmlProfile())}, {"documentUrl", url}}));
      QVERIFY2(probe, qPrintable(component.errorString()));
      QSignalSpy failed(probe.data(), SIGNAL(failed()));
      QTRY_VERIFY(!failed.isEmpty());
      QVERIFY(!probe->property("ready").toBool());
    };
    openFirst();
    blocked("lab-v1");
    approve();
    QTRY_VERIFY(hasFixtureImage(app.win));
    QVERIFY(web());
    const auto approved = web()->property("url").toUrl();
    QCOMPARE(approved.scheme(), "plunder-mail");
    // The same ID exists in both accounts. A sync reorders the rows and
    // the final refresh restores their original order without a new viewing.
    QPointer<QQuickItem> original = web();
    // Re-activating the selected row is still the same viewing.
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QVERIFY(!app.providers.busy());
    QVERIFY(original && web() == original && hasFixtureImage(app.win));
    QCOMPARE(web()->property("url").toUrl(), approved);
    QSignalSpy refresh(&app.providers, &ProviderSetup::mailReady);
    app.providers.poll({{"account","*"},{"folder","inbox"},{"offset",0},{"query",""},{"unread",false}});
    QTRY_COMPARE(list->property("currentIndex").toInt(), 1);
    QVERIFY(app.providers.syncing());
    QVERIFY(original && web() == original && hasFixtureImage(app.win));
    QCOMPARE(web()->property("url").toUrl(), approved);
    // No input in the reader while a new page pushes it out of view.
    auto *live = app.win->property("connectedMail").value<QObject *>();
    QVERIFY(live);
    QFile displace(app.dir.filePath("displace"));
    QVERIFY(displace.open(QIODevice::WriteOnly));
    displace.close();
    QTRY_COMPARE(live->property("total").toInt(), 52);
    QVERIFY(original && web() == original && hasFixtureImage(app.win));
    QCOMPARE(web()->property("url").toUrl(), approved);
    QFile finish(app.dir.filePath("finish"));
    QVERIFY(finish.open(QIODevice::WriteOnly));
    finish.close();
    QTRY_VERIFY(!refresh.isEmpty() && !app.providers.busy());
    QCOMPARE(refresh.size(), 1);
    QCOMPARE(live->property("offset").toInt(), 50);
    QVERIFY(finish.remove());
    QCOMPARE(refresh.first().first().toString(), "headers");
    QCOMPARE(list->property("currentIndex").toInt(), 0);
    QVERIFY(original && web() == original && hasFixtureImage(app.win));
    QCOMPARE(web()->property("url").toUrl(), approved);
    QVERIFY(!QFileInfo::exists(app.dir.filePath("requests")));
    QVERIFY(lock.lock());
    QTRY_VERIFY(!app.win->isVisible() && body->property("text").toString().isEmpty());
    QTRY_VERIFY(!original);
    denied(approved);
    denied(approved.resolved(QUrl("0")));
    lock.unlock();

    openFirst();
    QTRY_VERIFY(hasFixtureImage(app.win));
    QVERIFY(web()->property("url").toUrl() != approved);
    QPointer<QQuickItem> sharedView = web();
    QVERIFY(sharedView);
    const auto beforeSwitch = sharedView->property("url").toUrl();
    // Alternate cached responses with identical provider IDs in two accounts.
    // Time the return to the first painted frame containing the approved raster.
    if (qEnvironmentVariableIsSet("PLUNDER_HTML_PROBE")) {
      for (int i = 0; i < 20; ++i) {
        list->forceActiveFocus();
        QTest::keyClick(app.win, Qt::Key_J);
        blocked("two-v1");
        QElapsedTimer timer;
        list->forceActiveFocus();
        timer.start();
        QTest::keyClick(app.win, Qt::Key_K);
        while (!hasFixtureImage(app.win, true) && timer.elapsed() < 5000)
          QTest::qWait(5);
        const auto elapsed = timer.elapsed();
        QTRY_VERIFY(hasFixtureImage(app.win));
        qInfo() << "Cached HTML visible (ms)" << elapsed;
        QVERIFY(sharedView && web() == sharedView);
      }
    }
    auto *paper = visualChild(app.win->contentItem(), "newsletterSheet");
    QVERIFY(paper);
    QTRY_COMPARE(paper->opacity(), 1.);
    // Navigation revokes the previous content immediately. Only a blank
    // backdrop may remain while the next message loads.
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(paper->opacity(), 0.);
    QVERIFY(!hasFixtureImage(app.win, true));
    blocked("two-v1");
    QTRY_COMPARE(paper->opacity(), 1.);
    QVERIFY(!hasFixtureImage(app.win, true));
    QVERIFY(sharedView && web() == sharedView);
    QVERIFY(!web()->property("canGoBack").toBool());
    QVERIFY(web()->property("url").toUrl().host() != beforeSwitch.host());
    denied(beforeSwitch);
    denied(beforeSwitch.resolved(QUrl("0")));
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_K);
    QTRY_VERIFY(hasFixtureImage(app.win));
    QVERIFY(sharedView && web() == sharedView);
    QVERIFY(!web()->property("canGoBack").toBool());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("requests")));
    // A final refresh that only contains the other account must revoke
    // both URLs even though its provider ID and generation match.
    const auto removedUrl = web()->property("url").toUrl();
    QFile removed(app.dir.filePath("removed"));
    QVERIFY(removed.open(QIODevice::WriteOnly));
    removed.close();
    app.providers.refresh();
    QTRY_COMPARE(list->property("count").toInt(), 1);
    blocked("two-v1");
    QTRY_VERIFY(!sharedView);
    denied(removedUrl);
    denied(removedUrl.resolved(QUrl("0")));
    QVERIFY(removed.remove());
    QVERIFY(QFile::remove(app.dir.filePath("saved")));
    QVERIFY(lock.lock());
    QTRY_VERIFY(!app.win->isVisible());
    lock.unlock();

    QFile delay(app.dir.filePath("delay"));
    QVERIFY(delay.open(QIODevice::WriteOnly));
    delay.close();
    QFile waiting(app.dir.filePath("waiting"));
    QSignalSpy replies(&app.providers, &ProviderSetup::mailReady);
    const auto delayApproval = [&] {
      blocked("lab-v1");
      replies.clear();
      const auto titleX = app.item("liveTitle")->mapToScene(QPointF()).x();
      approve();
      QTRY_VERIFY(waiting.exists() && app.providers.busy());
      auto *progress = app.item("liveProgress");
      QTRY_COMPARE(progress->property("text").toString(), "Downloading images…");
      QCOMPARE(progress->width(), 36);
      QCOMPARE(app.item("liveTitle")->mapToScene(QPointF()).x(), titleX);
      QVERIFY(!app.item("liveTitle")->property("truncated").toBool());
      QTest::mouseMove(app.win, progress->mapToScene(QPointF(18,18)).toPoint());
      QTRY_VERIFY(progress->property("hovered").toBool());
      const auto captures = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE");
      if (!captures.isEmpty()) {
        QTest::qWait(750);
        QVERIFY(app.win->grabWindow().save(captures + "/Downloading.png"));
      }
      QVERIFY(waiting.remove());
    };
    const auto lockReader = [&] {
      QVERIFY(web());
      const auto previous = web()->property("url").toUrl();
      QVERIFY(lock.lock());
      QTRY_VERIFY(!app.providers.busy() && body->property("text").toString().isEmpty());
      for (const auto &reply : replies)
        QVERIFY(!reply.at(3).toMap().value("imageResult").toBool());
      denied(previous);
    };

    // Same provider ID and generation, different account.
    openFirst();
    delayApproval();
    QVERIFY(web());
    const auto first = web()->property("url").toUrl();
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_J);
    blocked("two-v1");
    denied(first);
    lockReader();
    lock.unlock();
    QTRY_VERIFY(list->hasActiveFocus() && !app.providers.busy());
    QTest::keyClick(app.win, Qt::Key_J);
    blocked("two-v1");

    // Replace the original connection while locked, reusing its alias and ID.
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_K);
    delayApproval();
    lockReader();
    QFile replacement(app.dir.filePath("replaced"));
    QVERIFY(replacement.open(QIODevice::WriteOnly));
    replacement.close();
    lock.unlock();
    openFirst();
    blocked("lab-v2");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void connectedPermissions() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
status)
  mode=0
  if test -f indexed; then mode=1; fi
  focus=false
  paused=false
  if test -f paused; then paused=true; fi
  address=""
  label=""
  if test -f focused && test "$paused" = false; then focus=true; fi
  if test -f focus-address; then address=maya@example.invalid; fi
  if test -f focus-label; then label=Studio; fi
  report=null
  if test -f report; then report='{"remote":4,"tracker":2}'; fi
  echo '{"account":"lab","status":"connected","generation":"v1","sender":"alex@example.invalid","identities":["alex@example.invalid","studio@example.invalid"],"attachmentIndex":{"mode":'"$mode"',"max":3,"total":4,"ready":2,"failed":0},"focusPaused":'"$paused"',"focused":'"$focus"',"focusSender":"'"$address"'","focusLabel":"'"$label"'","privacyReport":'"$report"'}' ;;
headers|browse) echo '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":0,"headers":[]}' ;;
draft)
  data=$(cat)
  case "$data" in
    *'"action":"list"'*) echo '{"headers":[{"account":"lab","generation":"v1","id":"draft","revision":1,"sender":"Maya Chen","subject":"Winter field notes","received":1798362000}],"total":1,"offset":0}' ;;
    *review-info*) echo '{"id":"draft","revision":1,"artifact":"bundle","files":[{"name":"notes.txt","token":"file"}]}' ;;
    *review-draft*)
      test "$3" = lab
      echo "$data" | grep -q draft.read
      if echo "$data" | grep -Eq 'fileToken|draft.write|attachments.read'; then exit 1; fi
      echo '{"id":"draft","revision":1,"body":"Hello Maya,\n\nHere are the notes from our winter field trip.\n\nAlex","issues":[],"changed":true,"review":"approved"}' ;;
    *apply-review*)
      echo "$data" | grep -q draft.write
      echo "$data" | grep -q approved
      touch saved
      echo '{"id":"draft","revision":2}' ;;
    *) exit 1 ;;
  esac ;;
manage)
  case "$(cat)" in
    *attachment-index*) touch indexed ;;
    *privacy-report*) touch report ;;
    *pause-focus*true*) touch paused ;;
    *pause-focus*false*) mv paused resumed ;;
    *maya@example.invalid*Studio*) touch focus-label ;;
    *maya@example.invalid*) touch focus-address ;;
    *focus*) test "$3" = lab; touch focused ;;
    *robot@example.invalid*) test "$3" = lab; touch sender-rule ;;
    *studio@example.invalid*) touch writing ;;
    *) exit 1 ;;
  esac
  echo '{}' ;;
*) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open());
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    QTRY_VERIFY(!app.providers.busy());
    app.win->resize(1440, 1024);
    app.call("navigate", "live:drafts");
    QTRY_COMPARE(app.item("liveList")->property("count").toInt(), 1);
    app.choose("liveDraftTools");
    auto *confirm = app.item("draftReviewConfirm");
    QTRY_VERIFY(confirm && confirm->isVisible() && confirm->isEnabled());
    confirm->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(confirm->property("text").toString(), QString("Save changes"));
    QVERIFY(!QFileInfo::exists(app.dir.filePath("saved")));
    auto capture = [&](const QString &name) {
      if (const auto path = qEnvironmentVariable("PLUNDER_PERMISSION_CAPTURE"); !path.isEmpty()) {
        QTest::qWait(120);
        QVERIFY(app.win->grabWindow().save(path + name + ".png"));
      }
    };
    capture("Drafts");
    app.win->resize(640, 480);
    capture("Compact");
    confirm->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("saved")) && !app.providers.busy());
    app.win->resize(1100, 800);
    app.call("preferences");
    auto *prefs = app.win->findChild<QObject *>("preferencesSheet");
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(prefs && prefs->setProperty("page", 4));
    QTRY_VERIFY(visualChild(app.win->contentItem(), "privacyReport-lab"));
    auto *report = visualChild(app.win->contentItem(), "privacyReport-lab");
    report->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("report")) && !app.providers.busy());
    QTRY_COMPARE(app.providers.accounts().first().toMap()["privacyReport"].toMap()["tracker"].toInt(), 2);
    auto *mode = visualChild(app.win->contentItem(), "indexMode-lab");
    QTRY_VERIFY(mode && mode->isEnabled());
    mode->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("indexed")) && !app.providers.busy());
    QTRY_COMPARE(app.providers.accounts().first().toMap()["attachmentIndex"].toMap()["mode"].toInt(), 1);
    capture("Privacy");
    QVERIFY(prefs->setProperty("page", 6));
    auto *focus = app.item("focusAccount");
    QTRY_VERIFY(focus && focus->isVisible() && focus->isEnabled());
    focus->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("focused")) && !app.providers.busy());
    auto *sender = app.item("focusSender");
    QTRY_VERIFY(sender && sender->isVisible());
    sender->forceActiveFocus();
    sender->setProperty("text", "maya@example.invalid");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("focus-address")) && !app.providers.busy());
    auto *label = app.item("focusLabel");
    QTRY_VERIFY(label && label->isVisible() && label->isEnabled());
    label->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("focus-label")) && !app.providers.busy());
    QTRY_COMPARE(label->property("currentText").toString(), QString("Studio"));
    auto *pause = app.item("pauseFocus");
    QTRY_VERIFY(pause && pause->isEnabled());
    pause->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!label->isVisible() && !app.providers.busy());
    QTRY_COMPARE(pause->property("text").toString(), QString("Resume Focus"));
    pause->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(label->isVisible() && !app.providers.busy());
    QTRY_COMPARE(sender->property("text").toString(), QString("maya@example.invalid"));
    QTRY_VERIFY(visualChild(app.win->contentItem(), "mutedSender-lab"));
    auto *muted = visualChild(app.win->contentItem(), "mutedSender-lab");
    muted->setProperty("text", "robot@example.invalid");
    muted->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("sender-rule")) && !app.providers.busy());
    capture("Notifications");
    QVERIFY(prefs->setProperty("page", 7));
    auto *from = app.item("writingFrom");
    QTRY_VERIFY(from && from->isVisible());
    from->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(from->property("currentText").toString(), QString("studio@example.invalid"));
    capture("Writing");
    app.item("saveWriting")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("writing")) && !app.providers.busy());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void connectedReminderHistory() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
status) echo '{"account":"lab","status":"connected","generation":"v1","reminderScope":"fixture","badges":{"follow-ups":1}}' ;;
headers) echo '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":0,"headers":[]}' ;;
browse)
  data=$(cat)
  case "$data" in
    *inbox*) echo '{"account":"lab","generation":"v1","status":"connected","offset":0,"total":0,"headers":[]}' ;;
    *attachments*)
      case "$data" in *Proof.pdf*) touch file-search ;; esac
      echo '{"account":"*","status":"local","offset":0,"total":1,"headers":[{"account":"lab","generation":"v1","id":"proof","sender":"Maya","subject":"Documents","attachment":true,"filenames":"Proof.pdf","received":1798362000}]}' ;;
    *tasks-done*) touch tasks-done; echo '{"account":"*","status":"local","offset":0,"total":0,"headers":[]}' ;;
    *tasks*) touch tasks; echo '{"account":"*","status":"local","offset":0,"total":0,"headers":[]}' ;;
    *waiting-for*) touch waiting; echo '{"account":"*","status":"local","offset":0,"total":1,"headers":[{"account":"lab","generation":"v1","id":"later","sender":"Maya Chen","subject":"Review notes","received":1798362000,"waiting":true,"reminder":1798485600}]}' ;;
    *follow-ups-completed*)
      echo '{"account":"*","status":"local","offset":0,"total":2,"headers":[{"account":"lab","generation":"v1","id":"reply","subject":"Winter field notes","sender":"Maya Chen","received":1798362000,"completed":1798453200,"byReply":true,"previousDue":1798485600,"completionCount":1},{"account":"lab","generation":"v1","id":"done","subject":"Studio proofs","sender":"Alex Morgan","received":1798362000,"completed":1798448400,"byReply":false,"previousDue":1798452000,"completionCount":2}]}' ;;
    *) echo '{"account":"*","status":"local","offset":0,"total":1,"headers":[{"account":"lab","generation":"v1","id":"later","subject":"Review notes","sender":"Maya Chen","received":1798362000,"reminder":1798485600}]}' ;;
  esac ;;
desktop-read) cat >/dev/null; echo '{"text":"Thanks for the field notes.","files":[{"part":1,"name":"Draft.png","size":68}]}' ;;
review-upload) cat >/dev/null; echo '{"target":"https:\/\/cloud.example.invalid/files/Draft.png"}' ;;
upload-part) grep -q 'approvedTarget'; touch uploaded; echo '{"uploaded":true}' ;;
preview-part) grep -q '"part":1'; echo '{"part":1,"generation":"v1","png":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}' ;;
manage)
  data=$(cat)
  case "$data" in
    *open-note*) echo '{"id":"reply","note":"Local only","revision":"one"}' ;;
    *save-note*) echo "$data" | grep -q "Private edit"; echo "$data" | grep -q '"task":"open"'; touch noted; echo '{"id":"reply"}' ;;
    *) exit 1 ;;
  esac ;;
*) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open());
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    QTRY_VERIFY(!app.providers.busy());
    app.win->resize(1440, 1024);
    app.call("navigate", "live:follow-ups");
    auto *list = app.item("liveList");
    auto *completed = app.item("completedReminders");
    QTRY_VERIFY(completed->isVisible() && completed->isEnabled() && list->property("count").toInt() == 1);
    app.click("waitingReminders");
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("waiting")) && !app.providers.busy());
    QVERIFY(app.item("waitingReminders")->property("current").toBool());
    completed->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QTRY_VERIFY(completed->property("current").toBool() && !app.providers.busy());
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    auto *first = visualChild(list, "providerRow-0");
    QTRY_VERIFY(first && first->isVisible());
    QVERIFY(first->property("message").value<QJSValue>().property("preview").toString().contains("Reply received"));
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.item("liveBody")->property("text").toString().contains("field notes"));
    if (const auto path = qEnvironmentVariable("PLUNDER_HISTORY_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(250);
      QVERIFY(app.win->grabWindow().save(path + ".png"));
    }
    QTRY_VERIFY(!app.providers.busy());
    auto *preview = visualChild(app.win->contentItem(), "previewPart-1");
    QTRY_VERIFY(preview && preview->isVisible() && preview->isEnabled());
    preview->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("liveAttachmentPreview"));
    QTRY_COMPARE(app.item("attachmentThumbnail")->property("status").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("liveAttachmentPreview"));
    auto *upload = visualChild(app.win->contentItem(), "uploadPart-1");
    QVERIFY(upload);
    upload->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("webDavSheet"));
    app.item("webDavFolder")->setProperty("text", "https://cloud.example.invalid/files/");
    app.click("webDavConfirm");
    QTRY_VERIFY(app.item("webDavUser")->isVisible());
    QVERIFY(!QFileInfo::exists(app.dir.filePath("uploaded")));
    app.item("webDavUser")->setProperty("text", "fixture");
    app.item("webDavPassword")->setProperty("text", "test-only");
    app.click("webDavConfirm");
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("uploaded")) && !app.popupVisible("webDavSheet"));
    app.choose("livePrivateNote");
    auto *note = app.item("privateNoteText");
    QTRY_VERIFY(note && note->isVisible() && note->property("text").toString() == "Local only" && !app.providers.busy());
    note->setProperty("text", "Private edit");
    auto *task = app.item("privateNoteTask");
    QTRY_VERIFY(task && task->isEnabled());
    task->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(task->property("currentIndex").toInt(), 1);
    if (const auto path = qEnvironmentVariable("PLUNDER_HISTORY_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(path + "-note.png"));
    }
    app.item("savePrivateNote")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("noted")) && !app.providers.busy());
    QVERIFY(!app.item("liveBody")->property("text").toString().contains("Private edit"));
    app.win->resize(640, 480);
    QTRY_VERIFY(!list->isVisible());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->isVisible() && app.item("activeReminders")->mapToScene({}).y() > 0);
    if (const auto path = qEnvironmentVariable("PLUNDER_HISTORY_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(250);
      QVERIFY(app.win->grabWindow().save(path + "-compact.png"));
    }
    app.click("activeReminders");
    QTRY_COMPARE(list->property("count").toInt(), 1);
    QTRY_VERIFY(!app.providers.busy());
    app.call("navigate", "live:notes");
    QTRY_VERIFY(!app.providers.busy() && visualChild(app.win->contentItem(), "notesTab-tasks"));
    auto *tasks = visualChild(app.win->contentItem(), "notesTab-tasks");
    tasks->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.providers.busy() && QFileInfo::exists(app.dir.filePath("tasks")));
    auto *done = visualChild(app.win->contentItem(), "notesTab-tasks-done");
    QVERIFY(done && done->isVisible());
    done->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.providers.busy() && QFileInfo::exists(app.dir.filePath("tasks-done")));
    app.call("navigate", "live:attachments");
    QTRY_VERIFY(!app.providers.busy() && visualChild(list, "providerRow-0"));
    QTRY_COMPARE(visualChild(list, "providerRow-0")->property("message").value<QJSValue>().property("preview").toString(), QString("Proof.pdf"));
    auto *search = app.item("liveSearch");
    QTRY_VERIFY(search && search->isVisible());
    search->forceActiveFocus();
    search->setProperty("text", "Proof.pdf");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(!app.providers.busy() && QFileInfo::exists(app.dir.filePath("file-search")));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void connectedFollowUps() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"SH(#!/bin/sh
set -eu
cd "$PLUNDER_RUNTIME_DIR"
case "$2" in
status)
  active=false
  test ! -e approval || active=true
  echo '{"account":"lab","status":"connected","generation":"v1","automation":{"enabled":'$active',"scope":"fixture","time":"09:00","cancel":true}}' ;;
headers|browse)
  if test "$2" = browse; then cat >/dev/null; fi
  echo '{"account":"lab","status":"connected","generation":"v1","offset":0,"total":0,"headers":[]}' ;;
manage) test "$3" = lab; cat > approval; echo '{}' ;;
*) exit 1 ;;
esac
)SH");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("tokyo-night");
    QVERIFY(app.open());
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    QTRY_VERIFY(!app.providers.busy());
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    for (int i = 0; i < 5; ++i)
      QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(app.item("automaticAccount")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Tab);
    auto *toggle = app.item("automaticEnabled");
    QTRY_VERIFY(toggle->hasActiveFocus());
    QVERIFY(!toggle->property("checked").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.popupVisible("automaticReview"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("automaticReview"));
    QFile approval(app.dir.filePath("approval"));
    QVERIFY(!approval.exists());
    QVERIFY(app.popupVisible("preferencesSheet"));
    QTRY_VERIFY(toggle->isVisible() && toggle->isEnabled() && toggle->mapToScene({}).x() > 600);
    QTRY_COMPARE(toggle->width(), 44.);
    app.click("automaticEnabled");
    QTRY_VERIFY(app.popupVisible("automaticReview"));
    QTRY_VERIFY(app.item("automaticConfirm")->isEnabled() && app.item("automaticConfirm")->mapToScene({}).x() > 500);
    app.click("automaticConfirm");
    QTRY_VERIFY(toggle->property("checked").toBool() && !app.providers.busy());
    QVERIFY(approval.open(QIODevice::ReadOnly));
    const auto data = QJsonDocument::fromJson(approval.readAll()).object();
    QCOMPARE(data["action"].toString(), QString("automatic-follow-ups"));
    QCOMPARE(data["scope"].toString(), QString("fixture"));
    QCOMPARE(data["time"].toString(), QString("09:00"));
    QVERIFY(data["enabled"].toBool() && data["cancel"].toBool());
    QVERIFY(app.item("automaticTime")->isEnabled());
    if (const auto path = qEnvironmentVariable("PLUNDER_AUTO_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(5500);
      QVERIFY(app.win->grabWindow().save(path + ".png"));
      app.win->resize(640, 480);
      QTest::qWait(250);
      QVERIFY(app.win->grabWindow().save(path + "-compact.png"));
    }
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void senderAvatars() {
    Desktop app;
    QVERIFY(QFile(app.dir.filePath("readonly.sqlite")).open(QIODevice::WriteOnly));
    // A synthetic site icon with transparent corners, served by the fixture.
    QImage icon(64, 64, QImage::Format_ARGB32_Premultiplied);
    icon.fill(Qt::transparent);
    QPainter art(&icon);
    art.setRenderHint(QPainter::Antialiasing);
    art.setPen(Qt::NoPen);
    art.setBrush(QColor("#263457"));
    art.drawRoundedRect(icon.rect(), 14, 14);
    art.setBrush(QColor("#ffd37a"));
    art.drawEllipse(QPoint(45, 18), 8, 8);
    art.setBrush(Qt::white);
    art.drawPolygon(QPolygon{{5, 51}, {25, 16}, {39, 39}, {46, 30}, {59, 51}});
    art.end();
    QVERIFY(icon.save(app.dir.filePath("site.png")));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"JS(#!/usr/bin/env node
const fs = require('node:fs')
process.chdir(process.env.PLUNDER_RUNTIME_DIR)
const emit = value => console.log(JSON.stringify(value))
const account = {account:'lab',generation:'v1',status:'connected'}
const row = {...account,senderDomain:'studio.example.org',received:1798472520,inbox:true,unread:true}
switch(process.argv[3]) {
 case 'status': emit(account); break
 case 'headers': case 'browse':
   emit({...account,account:process.argv[4],offset:0,total:3,headers:[
     {...row,id:'one',sender:'Maya Chen <maya@Studio.Example.org>',subject:'Winter field notes',attachment:true,
       preview:'The first proofs are in. I tried a quieter cover this time, with more room for the landscape.'},
     {...row,id:'two',sender:'Leo Park <leo@studio.example.org>',subject:'Studio time',unread:false,
       preview:'The studio is free on Friday morning. Does ten work for you?'},
     {...row,id:'three',sender:'rosa.rivera@news.example.org',senderDomain:'news.example.org',subject:'The winter issue',starred:true,
       preview:'Our new issue is ready, with a field guide to the coast and an interview with the illustrator.'}
   ]}); break
 case 'desktop-favicons': {
   const batch = JSON.parse(fs.readFileSync(0,'utf8'))
   fs.appendFileSync('lookups',Object.keys(batch).sort().join(',')+'\n')
   const finish = () => {
     if (!fs.existsSync('release')) return setTimeout(finish,20)
     emit({domain:'news.example.org',png:''})
     emit({domain:'studio.example.org',png:fs.readFileSync('site.png').toString('base64')})
   }
   finish(); break
 }
 default: process.exit(1)
}
)JS");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    QVERIFY(app.open());
    const auto capture = [&](const QString &name) {
      if (const auto dir = qEnvironmentVariable("PLUNDER_AVATAR_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/" + name + ".png"));
      }
    };
    auto *list = app.item("liveList");
    auto row = [&](int i) { return visualChild(list, "providerRow-" + QString::number(i)); };
    auto avatar = [&](int i) { return row(i) ? visualChild(row(i), "rowAvatar") : nullptr; };
    QTRY_VERIFY(list->hasActiveFocus() && row(2));
    QVERIFY(!avatar(0));
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.popupVisible("preferencesSheet"));
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(app.item("senderPhotos")->isVisible());
    app.item("senderPhotos")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(avatar(0));
    QCOMPARE(avatar(0)->property("initials").toString(), "MC");
    QCOMPARE(avatar(2)->property("initials").toString(), "RR");
    QCOMPARE(avatar(0)->width(), 40);
    QCOMPARE(avatar(0)->height(), 40);
    QCOMPARE(avatar(0)->property("radius").toInt(), 20);
    QFile lookups(app.dir.filePath("lookups"));
    QVERIFY(!lookups.exists());
    app.item("senderIcons")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    capture("Prefs-Appearance");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus() && lookups.exists());
    app.win->resize(800, 1000);
    QTRY_VERIFY(app.win->property("narrow").toBool() && avatar(0));
    QVERIFY(!avatar(0)->property("hasIcon").toBool());
    QTest::keyClick(app.win, Qt::Key_Down);
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    app.providers.serviceProgress(true, 10, false, false);
    QTest::keyClick(app.win, Qt::Key_Down);
    QCOMPARE(list->property("currentIndex").toInt(), 2);
    QVERIFY(!app.providers.foregroundBusy());
    QVERIFY(QFile(app.dir.filePath("release")).open(QIODevice::WriteOnly));
    QTRY_VERIFY(avatar(0)->property("hasIcon").toBool() && avatar(1)->property("hasIcon").toBool());
    QTRY_VERIFY(avatar(0)->isVisible());
    QVERIFY(!avatar(2)->property("hasIcon").toBool());
    QCOMPARE(list->property("currentIndex").toInt(), 2);
    app.providers.serviceProgress(false, 10, false, false);
    QTRY_VERIFY(avatar(0));
    capture("icons");
    if (const auto dir = qEnvironmentVariable("PLUNDER_AVATAR_CAPTURE"); !dir.isEmpty()) {
      app.win->resize(640, 480);
      capture("avatars-on");
    }
    const auto inset = row(0)->property("textInset");
    const auto center = avatar(0)->mapToScene(avatar(0)->boundingRect().center());
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(visualChild(list, "rowCheck-0"));
    QVERIFY(!avatar(0) && !avatar(2));
    QCOMPARE(row(0)->property("textInset"), inset);
    auto *box = visualChild(list, "rowCheck-0");
    QCOMPARE(box->mapToScene(box->boundingRect().center()), center);
    QTest::mouseClick(app.win, Qt::LeftButton, {}, center.toPoint());
    QTRY_COMPARE(app.item("liveTitle")->property("text").toString(), "2 selected");
    capture("checks");
    QTest::mouseMove(app.win, QPoint(5, 5));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(avatar(0) && avatar(0)->property("hasIcon").toBool());
    if (const auto dir = qEnvironmentVariable("PLUNDER_AVATAR_CAPTURE"); !dir.isEmpty()) {
      app.theme.setChoice("mac-dark");
      capture("avatars-dark");
    }
    QVERIFY(lookups.open(QIODevice::ReadOnly));
    QCOMPARE(lookups.readAll(), "news.example.org,studio.example.org\n");
    app.win->setProperty("senderIcons", false);
    QTRY_VERIFY(!avatar(0)->property("hasIcon").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void connectedDailyMail() {
    Desktop app;
    QVERIFY(QFile(app.dir.filePath("readonly.sqlite")).open(QIODevice::WriteOnly));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"JS(#!/usr/bin/env node
const fs = require('node:fs')
process.chdir(process.env.PLUNDER_RUNTIME_DIR)
const emit = value => console.log(JSON.stringify(value))
const input = () => JSON.parse(fs.readFileSync(0,'utf8'))
const account = {account:'lab', generation:'v1', writable:true, status:'connected'}
const row = {...account,id:'one',sender:'Maya Chen',subject:'Winter field notes',received:1798472520,
  gmail:true,inbox:true,conversationCount:2,starred:fs.existsSync('starred'),unread:true,
  preview:'The new proofs are ready for review. Can we meet on Friday?'}
const second = {...account,id:'two',sender:'Leo Park',subject:'Studio time',received:1798472400,gmail:true,inbox:true}
switch(process.argv[3]){
 case 'status': emit({...account,smartFolders:[{name:'Proofs',query:'subject:proof',unread:false}]}); break
 case 'headers': case 'browse': {
   const {folder,query}=process.argv[3]==='browse'?input():{folder:'all'}
   const reply={...row,id:'three',subject:'Re: Winter field notes',inbox:false,attachment:true}
   const headers=folder==='conversation' && JSON.parse(query).id==='one' ? [row,reply] :
     query ? (folder==='all' && query==='from:maya has:attachment' ? [reply] : []) : [row,second]
   const held=()=>folder==='inbox' && fs.existsSync('hold-refresh')
   if(held()) fs.writeFileSync('refresh-started','')
   const finish=()=>held() ? setTimeout(finish,20) :
     emit({...account,account:process.argv[4],offset:0,total:headers.length,headers,queryError:query==='xyz:unknown'})
   finish()
   break
 }
 case 'desktop-read': input(); fs.writeFileSync('fetched',''); emit({text:'Body'}); break
 case 'edit': {
   const {ids,action}=input()
   if(ids[0]!=='one') process.exit(1)
   if(fs.existsSync('fail')) { fs.writeFileSync('rejected',''); process.exit(1) }
   if(action==='star') fs.writeFileSync('starred','')
   else if(action==='unstar') fs.unlinkSync('starred')
   const finish=()=>fs.existsSync('hold') ? setTimeout(finish,20) : emit({updated:1,generation:'v1'})
   finish()
   break
 }
 default: process.exit(1)
}
)JS");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice(qEnvironmentVariable("PLUNDER_DAILY_THEME", "light"));
    QVERIFY(app.open());
    app.win->resize(1440, 1024);
    auto *list = app.item("liveList");
    auto *field = app.item("liveSearch");
    const auto capture = [&](const QString &name) {
      if (const auto dir = qEnvironmentVariable("PLUNDER_DAILY_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/" + name + ".png"));
      }
    };
    const auto clickRow = [&](const QString &name) {
      QTRY_VERIFY(visualChild(list, name) && visualChild(list, name)->isVisible());
      auto *item = visualChild(list, name);
      QTest::mouseClick(app.win, Qt::LeftButton, {}, item->mapToScene(item->boundingRect().center()).toPoint());
    };
    QTRY_VERIFY(list->hasActiveFocus() && list->property("count").toInt() == 2);
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    QCOMPARE(visualChild(list, "providerRow-0")->height(), 96);
    capture("inbox");
    app.win->resize(800, 1000);
    QTRY_VERIFY(app.win->property("narrow").toBool());
    app.providers.serviceProgress(true, 10, false, false);
    QVERIFY(QFile(app.dir.filePath("hold")).open(QIODevice::WriteOnly));
    QTest::keyClick(app.win, Qt::Key_S);
    QTRY_VERIFY(QFile::exists(app.dir.filePath("starred")));
    QTest::keyClick(app.win, Qt::Key_Down);
    QCOMPARE(list->property("currentIndex").toInt(), 1);
    QVERIFY(QFile::remove(app.dir.filePath("hold")));
    app.providers.serviceProgress(false, 10, false, false);
    QTRY_VERIFY(!app.providers.busy() && !app.providers.editBusy());
    QTest::keyClick(app.win, Qt::Key_Up);
    clickRow("rowStar-0");
    QTRY_VERIFY(!QFile::exists(app.dir.filePath("starred")) && !app.providers.busy() && !app.providers.editBusy());
    QTRY_VERIFY(list->hasActiveFocus());
    clickRow("rowCheck-0");
    QTRY_COMPARE(app.item("liveTitle")->property("text").toString(), "1 selected");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_F10, Qt::ShiftModifier);
    QTRY_VERIFY(app.popupVisible("rowActions"));
    capture("menu");
    app.click("rowMove");
    QTRY_VERIFY(app.popupVisible("moveMessage"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("moveMessage"));
    capture("list");
    // A refresh of the current inbox must yield to the clicked conversation.
    QVERIFY(QFile(app.dir.filePath("hold-refresh")).open(QIODevice::WriteOnly));
    app.providers.serviceProgress(true, 11, false, false);
    app.providers.refresh();
    QTRY_VERIFY(QFile::exists(app.dir.filePath("refresh-started")));
    clickRow("rowThread-0");
    QTRY_VERIFY(app.item("threadBack")->isVisible());
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QTRY_COMPARE(visualChild(list, "providerRow-1")->property("subject").toString(), "Re: Winter field notes");
    QVERIFY(QFile::remove(app.dir.filePath("hold-refresh")));
    app.providers.serviceProgress(false, 11, false, false);
    capture("conversation");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.item("threadBack")->isVisible() && list->hasActiveFocus() && !app.providers.busy());
    QTRY_COMPARE(list->property("currentIndex").toInt(), 0);
    // With the inbox idle, open the same conversation from the row menu.
    QTest::keyClick(app.win, Qt::Key_F10, Qt::ShiftModifier);
    QTRY_VERIFY(app.popupVisible("rowActions"));
    auto *conversation = app.item("rowConversation");
    QVERIFY(conversation && conversation->isEnabled());
    const int items = app.win->findChild<QObject *>("rowActions")->property("count").toInt();
    for (int i = 0; i < items && !conversation->property("highlighted").toBool(); ++i)
      QTest::keyClick(app.win, Qt::Key_Down);
    QVERIFY(conversation->property("highlighted").toBool());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.item("threadBack")->isVisible() && list->property("count").toInt() == 2);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.item("threadBack")->isVisible() && list->hasActiveFocus() && !app.providers.busy());
    app.win->resize(640, 480);
    const auto search = [&](const QString &query) {
      field->forceActiveFocus();
      field->setProperty("text", query);
      QTest::keyClick(app.win, Qt::Key_Return);
      QTRY_VERIFY(!app.providers.busy());
    };
    auto *empty = app.item("liveEmpty");
    field->forceActiveFocus();
    QTRY_VERIFY(app.item("liveScope")->isVisible() && app.item("liveScope")->width() > 240);
    app.click("liveScope");
    QTRY_VERIFY(app.popupVisible("liveScopeMenu"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("liveScopeMenu"));
    search("xyz:unknown");
    QTRY_COMPARE(empty->property("actionText").toString(), "Edit search");
    search("from:maya has:attachment");
    QTRY_COMPARE(empty->property("actionText").toString(), "Search all downloaded mail");
    capture("empty-small");
    app.win->resize(1440, 1024);
    capture("empty");
    QVERIFY(QMetaObject::invokeMethod(empty, "action"));
    QTRY_COMPARE(list->property("count").toInt(), 1);
    QCOMPARE(field->property("text").toString(), "from:maya has:attachment");
    capture("search");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QCOMPARE(field->property("text").toString(), "");
    app.call("navigate", "smart:lab:Proofs");
    QTRY_COMPARE(field->property("text").toString(), "subject:proof");
    QTRY_COMPARE(app.item("liveTitle")->property("text").toString(), "Proofs");
    app.call("navigate", "provider:*");
    QTRY_VERIFY(list->hasActiveFocus() && list->property("count").toInt() == 2);
    QVERIFY(QFile(app.dir.filePath("fail")).open(QIODevice::WriteOnly));
    QTest::keyClick(app.win, Qt::Key_S);
    const auto starred = [&] {
      auto *live = app.win->property("connectedMail").value<QObject *>();
      return live->property("current").value<QJSValue>().property("starred").toBool();
    };
    QVERIFY(starred());
    QTRY_VERIFY(QFile::exists(app.dir.filePath("rejected")) && !starred());
    QTRY_VERIFY(!app.providers.busy() && !app.providers.editBusy());
    QCOMPARE(list->property("currentIndex").toInt(), 0);
    QVERIFY(!QFile::exists(app.dir.filePath("fetched")));
    QVERIFY(app.errors.isEmpty());
  }

  void connectedForwardAndArchive() {
    Desktop app;
    QVERIFY(QFile(app.dir.filePath("readonly.sqlite")).open(QIODevice::WriteOnly));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    runner.write(R"JS(#!/usr/bin/env node
const fs = require('node:fs')
process.chdir(process.env.PLUNDER_RUNTIME_DIR)
const emit = value => console.log(JSON.stringify(value))
const input = () => JSON.parse(fs.readFileSync(0,'utf8'))
const account = {account:'lab', generation:'v1', writable:true, status:'connected'}
const files = [{part:1,name:'Proof.pdf',size:8192}]
switch (process.argv[3]) {
 case 'status': emit({...account,sender:'lab@example.invalid'}); break
 case 'headers': case 'browse':
   if(process.argv[3]==='browse') input()
   emit({...account,offset:0,total:1,headers:[{...account,id:'one',sender:'Maya Chen',
     subject:'Winter field notes',received:1798472520,gmail:true,inbox:!fs.existsSync('archived')}]})
   break
 case 'desktop-read': input(); emit({text:'Here are the proofs.',reply:'maya@example.invalid',cc:'proof@example.invalid',files}); break
 case 'edit': {
   const {action}=input()
   fs.appendFileSync('moves', action+'\n')
   if (action==='archive') fs.writeFileSync('archived','')
   else fs.unlinkSync('archived')
   emit({updated:1,generation:'v1'})
   break
 }
 case 'draft': {
   const {action,content,id,revision}=input()
   if(action==='attach-forward'){
     if(content.forward.id!=='one' || content.forward.generation!=='v1' || content.forward.files[0].name!=='Proof.pdf') process.exit(1)
     fs.writeFileSync('requested','')
     const finish=()=>{
       if(fs.existsSync('hold')) return setTimeout(finish,20)
       if(fs.existsSync('fail')) process.exit(1)
       emit({id,revision:revision+1,added:[{token:'proof',name:'Proof.pdf',size:8192}]})
     }
     finish()
   } else {
     if(action==='checkpoint') fs.writeFileSync('recovery',JSON.stringify(content))
     emit({id,revision:revision+1})
   }
   break
 }
 default: process.exit(1)
}
)JS");
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("light");
    QVERIFY(app.open());
    auto *list = app.item("liveList");
    auto *archive = app.item("liveArchive");
    QTRY_VERIFY(list->hasActiveFocus() && list->property("count").toInt() == 1);
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "Inbox");
    QVERIFY(app.item("liveSync")->isVisible());
    app.call("navigate", "provider:lab");
    QTRY_VERIFY(list->hasActiveFocus() && list->property("count").toInt() == 1);
    QCOMPARE(app.item("liveTitle")->property("text").toString(), "All mail · lab");
    QTRY_VERIFY(visualChild(list, "providerRow-0"));
    QCOMPARE(visualChild(list, "providerRow-0")->property("accountName").toString(), "Inbox · lab");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.item("liveForward")->isVisible() && !app.providers.busy());
    QTRY_VERIFY(archive->isVisible() && archive->isEnabled());
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_VERIFY(QFile::exists(app.dir.filePath("archived")) && !app.providers.busy() &&
                archive->isVisible() && archive->isEnabled());
    QCOMPARE(archive->property("text").toString(), "Move to inbox");
    QCOMPARE(archive->property("hint").toString(), "");
    QSignalSpy triggered(archive->property("action").value<QObject *>(), SIGNAL(triggered(QObject*)));
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(triggered.count(), 0);
    const auto capture = [&](const QString &name) {
      if (const auto dir = qEnvironmentVariable("PLUNDER_SAFE_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(100);
        QVERIFY(app.win->grabWindow().save(dir + "/" + name + ".png"));
      }
    };
    capture("all-mail");
    app.click("liveArchive");
    QTRY_VERIFY(!QFile::exists(app.dir.filePath("archived")) && !app.providers.busy());
    QFile moves(app.dir.filePath("moves"));
    QVERIFY(moves.open(QIODevice::ReadOnly));
    QCOMPARE(moves.readAll(), "archive\ninbox\n");
    QTRY_VERIFY(app.item("liveForward")->isEnabled());
    auto *commands = app.win->property("commands").value<QObject *>();
    QVERIFY(QMetaObject::invokeMethod(commands,"restore",Q_ARG(QVariant,1),Q_ARG(QVariant,false)));
    app.item("liveSearch")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_X);
    QTest::keyClick(app.win, Qt::Key_F);
    QTest::keyClick(app.win, Qt::Key_A);
    QCOMPARE(app.item("liveSearch")->property("text").toString(), "xfa");
    QVERIFY(!app.popupVisible("draftEditor"));
    app.item("liveSearch")->setProperty("text", "");
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_A);
    QTRY_VERIFY(app.item("draftBody")->hasActiveFocus());
    QCOMPARE(app.item("draftCc")->property("text").toString(), "proof@example.invalid");
    QTest::keyClick(app.win, Qt::Key_F);
    QCOMPARE(app.item("draftBody")->property("text").toString(), "f");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.item("discardDraft")->isVisible());
    app.click("discardDraft");
    QTRY_VERIFY(!app.popupVisible("draftEditor") && !app.providers.busy() && app.item("liveForward")->isEnabled());
    QTest::keyClick(app.win, Qt::Key_F);
    auto *include = app.item("includeOriginalFiles");
    auto *omit = app.item("omitOriginalFiles");
    auto *to = app.item("draftTo");
    auto *body = app.item("draftBody");
    QTRY_VERIFY(include && include->isVisible() && to->hasActiveFocus());
    QCOMPARE(include->height(), 36.);
    QCOMPARE(omit->height(), 36.);
    to->setProperty("text","proof@example.invalid");
    auto *send = app.item("sendConnected");
    QVERIFY(send->isVisible() && !send->isEnabled());
    QVERIFY(!QFile::exists(app.dir.filePath("requested")));
    capture("forward");
    app.win->resize(640,480);
    QTRY_VERIFY(omit->mapToScene({}).x()+omit->width() <= 640 && body->height() > 20);
    capture("forward-small");
    QFile gate(app.dir.filePath("hold")), fail(app.dir.filePath("fail"));
    QVERIFY(gate.open(QIODevice::WriteOnly) && fail.open(QIODevice::WriteOnly));
    gate.close();
    fail.close();
    // The automatic checkpoint briefly disables Include files. Exercise
    // Tab after the edited recipient is saved, even on a slow test host.
    auto *editor = app.win->findChild<QObject *>("draftEditor");
    QVERIFY(editor);
    QTRY_VERIFY(!editor->property("recovery").toString().isEmpty() &&
                editor->property("recovery") == editor->property("wanted") && include->isEnabled());
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Tab);
    QTRY_VERIFY(include->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(QFile::exists(app.dir.filePath("requested")));
    QVERIFY(!send->isEnabled() && !omit->isEnabled());
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_X);
    QVERIFY(body->property("text").toString().startsWith("x"));
    QVERIFY(gate.remove());
    QTRY_VERIFY(include->isEnabled() && app.item("draftStatus")->property("text").toString().contains("original"));
    QVERIFY(!send->isEnabled() && body->property("text").toString().startsWith("x"));
    capture("forward-failed");
    QVERIFY(fail.remove());
    QVERIFY(QFile::remove(app.dir.filePath("requested")));
    QVERIFY(gate.open(QIODevice::WriteOnly));
    gate.close();
    QTRY_VERIFY(include->isEnabled());
    app.click("includeOriginalFiles");
    QTRY_VERIFY(QFile::exists(app.dir.filePath("requested")));
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Y);
    QVERIFY(gate.remove());
    QTRY_VERIFY(!include->isVisible() && send->isEnabled());
    QCOMPARE(app.item("draftFiles")->property("count").toInt(),1);
    auto recovery = [&] {
      QFile file(app.dir.filePath("recovery"));
      return file.open(QIODevice::ReadOnly) ? QJsonDocument::fromJson(file.readAll()).object() : QJsonObject{};
    };
    QTRY_VERIFY(recovery()["body"].toString().startsWith("xy") && recovery()["files"].toArray().size()==1);
    QVERIFY(recovery()["forward"].toObject().isEmpty());
    capture("included");
    QTest::keyClick(app.win,Qt::Key_Escape);
    QTRY_VERIFY(app.item("discardDraft")->isVisible());
    app.click("discardDraft");
    app.win->resize(1440,1024);
    QTRY_VERIFY(!body->isVisible() && !app.providers.busy() && app.item("liveForward")->isVisible());
    app.click("liveForward");
    QTRY_VERIFY(omit->isVisible() && omit->isEnabled());
    to->setProperty("text","proof@example.invalid");
    app.click("omitOriginalFiles");
    QTRY_VERIFY(send->isEnabled());
    QCOMPARE(app.item("draftFiles")->property("count").toInt(),0);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void liveMailbox() {
    Desktop app;
    QFile marker(app.dir.filePath("readonly.sqlite"));
    QVERIFY(marker.open(QIODevice::WriteOnly));
    marker.close();
    QVERIFY(writeImageResponse(app.dir, 40));
    QFile runner(app.dir.filePath("provider-test"));
    QVERIFY(runner.open(QIODevice::WriteOnly));
    const QByteArray script("#!/bin/sh\n"
        "set -eu\n"
        "cd \"$PLUNDER_RUNTIME_DIR\"\n"
        "test \"$1\" = provider\n"
        "case \"$2\" in\n"
        " status) while test -e hold-status; do sleep 0.05; done\n"
        " echo '{\"account\":\"lab\",\"status\":\"connected\",\"generation\":\"v1\",\"sender\":\"lab@example.invalid\",\"identities\":[\"lab@example.invalid\",\"alias@example.invalid\"],\"reminderScope\":\"reviewed\",\"followUpCommands\":[{\"id\":\"track-travel\",\"label\":\"Travel\",\"waiting\":true,\"route\":\"local\"}],\"smartFolders\":[{\"name\":\"Existing\",\"query\":\"Studio\",\"unread\":false}],\"policy\":{\"mode\":\"poll\"}}' ;;\n"
        " tick) echo '{\"headers\":42,\"arrivals\":0}' >&2; exec sleep 15 ;;\n"
        " sync) if test -e synced; then echo Offline >&2; exit 1; fi; touch synced\n"
        " test \"$PLUNDER_DESKTOP_PROGRESS\" = 1\n"
        " for page in 1 2; do echo '{\"headers\":1,\"alerts\":1,\"notification\":{\"sender\":\"Maya Chen\",\"subject\":\"Winter field notes\"}}'; done ;;\n"
        " headers|browse) if test \"$2\" = browse; then data=$(cat); echo \"$data\" > filter; fi\n"
        " if test \"$3\" = '*'; then\n"
        " echo '{\"account\":\"*\",\"status\":\"local\",\"offset\":0,\"total\":2,\"headers\":["
        "{\"account\":\"lab\",\"generation\":\"v1\",\"id\":\"remote-1\",\"subject\":\"One\",\"sender\":\"Lab\",\"received\":1},"
        "{\"account\":\"two\",\"generation\":\"v1\",\"id\":\"remote-1\",\"subject\":\"Two\",\"sender\":\"Two\",\"received\":1}]}' ; exit 0; fi\n"
        " test \"$3\" = lab; test \"$2\" = browse || test \"$4\" = 0\n"
        " label=; test ! -e tagged || label=Studio\n"
        " star=false; test ! -e starred || star=true\n"
        " if test -e synced; then\n"
        " echo '{\"account\":\"lab\",\"generation\":\"v1\",\"writable\":true,\"status\":\"connected\",\"offset\":0,\"total\":1,\"unread\":1,"
        "\"headers\":[{\"generation\":\"v1\",\"id\":\"remote-1\",\"account\":\"lab\",\"sender\":\"Maya Chen\","
        "\"label\":\"'\"$label\"'\",\"starred\":'\"$star\"',\"writable\":true,\"gmail\":true,\"inbox\":true,\"subject\":\"Studio proofs\",\"received\":1798479000,\"unread\":true}]}'\n"
        " else echo '{\"account\":\"lab\",\"status\":\"connected\",\"offset\":0,\"total\":0,\"headers\":[]}' ; fi ;;\n"
        " viewed) cat >> viewed; echo '{\"generation\":\"v1\",\"unread\":0,\"badges\":{\"inbox\":0}}' ;;\n"
        " manage) test \"$3\" = lab; data=$(cat); case \"$data\" in\n"
        " *macro-list*) echo '{\"generation\":\"v1\",\"macros\":[]}' ;;\n"
        " *macro-save*) echo \"$data\" > recording; echo '{\"generation\":\"v1\",\"macros\":[{\"source\":\"user\",\"name\":\"Sort\",\"steps\":[\"studio\",\"star\"]}]}' ;;\n"
        " *follow-up*) echo \"$data\" > reminder; echo '{}' ;; *) echo \"$data\" > snoozed; echo '{}' ;; esac ;;\n"
        " local-label) test \"$3\" = lab; test \"$(cat)\" = '{\"generation\":\"v1\",\"id\":\"remote-1\",\"label\":\"Studio\"}'\n"
        " touch tagged; echo '{\"generation\":\"v1\"}' ;;\n"
        " edit) test \"$3\" = lab; data=$(cat)\n"
        " case \"$data\" in *macro*) echo \"$data\" > replay; echo '{\"generation\":\"v1\",\"updated\":1}'; exit 0 ;; esac\n"
        " test \"$data\" = '{\"action\":\"star\",\"generation\":\"v1\",\"ids\":[\"remote-1\"]}'\n"
        " touch starred; echo '{\"updated\":1,\"generation\":\"v1\"}' ;;\n"
        " desktop-images) test \"$3\" = two; cat > image-request; cat image-response ;;\n"
        " desktop-read) test \"$#\" = 3; data=$(cat)\n"
        " if test \"$data\" = '{\"generation\":\"v1\",\"id\":\"remote-1\",\"refresh\":true}'; then\n"
        "   if test -e missing-html; then echo Missing >&2; exit 1; fi\n"
        "   touch \"checked-$3\"\n"
        " else\n"
        "   test \"$data\" = '{\"generation\":\"v1\",\"id\":\"remote-1\"}'\n"
        "   if test \"$3\" = two && test ! -e checked-two; then echo '{\"text\":\"Cached text\",\"legacy\":true,\"refreshHtml\":true}'; exit 0; fi\n"
        " fi\n"
        " if test \"$3\" = two; then echo '{\"text\":\"Second account\",\"imageCount\":2,\"document\":\"<center><h1>The winter issue is here</h1><p>New fiction, poetry and interviews, for the long evenings.</p><table><tr><td style=\\\"background:#16181d;color:#fff;padding:8px 20px;\\\">Read the issue</td></tr></table></center>LONG_ARTICLE\",\"html\":true,\"sheet\":{\"heading\":\"The winter issue is here\",\"paragraphs\":[\"New fiction, poetry and interviews.\"],\"imagesBlocked\":true}}'; exit 0; fi\n"
        " test \"$3\" = lab; touch fetched\n"
        " if test -e delay; then echo 'Fetching requested part' >&2; echo '{\"receivedBytes\":32768}' >&2; touch downloading; exec sleep 10; fi\n"
        " echo '{\"files\":[{\"name\":\"Proof.pdf\",\"size\":8192,\"part\":1}],\"replyIdentity\":\"alias@example.invalid\",\"reply\":\"maya@example.invalid\",\"cc\":\"studio@example.invalid\",\"refreshHtml\":true,\"text\":\"Here are the updated proofs. <b>Review</b> by Friday.\"}' ;;\n"
        " *) exit 1 ;;\n"
        "esac\n");
    runner.write(QByteArray(script).replace("LONG_ARTICLE", QByteArray("<p>More reading</p>").repeated(140)));
    runner.close();
    QVERIFY(runner.setPermissions(QFile::ReadOwner | QFile::ExeOwner));
    app.theme.setChoice("light");
    QVERIFY(app.open());
    QTRY_COMPARE(app.providers.accounts().size(), 1);
    auto capture = [&](const QString &name) {
      const auto dir = qEnvironmentVariable("PLUNDER_LIVE_CAPTURE");
      if (!dir.isEmpty()) {
        QTest::qWait(200);
        QVERIFY(app.win->grabWindow().save(dir + "/" + name + ".png"));
      }
    };
    const auto sample = app.ids();
    auto *list = app.item("liveList");
    auto *body = app.item("liveBody");
    QTRY_VERIFY(list && list->hasActiveFocus() && !app.providers.busy());
    QCOMPARE(list->property("count").toInt(), 0);
    app.call("navigate", "provider:lab");
    QTRY_VERIFY(list->hasActiveFocus() && !app.providers.busy());
    app.click("liveSync");
    QTRY_COMPARE(list->property("count").toInt(), 1);
    QVERIFY(!QFileInfo::exists(app.dir.filePath("fetched")));
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(body->property("text").toString().contains("<b>Review</b>"));
    QCOMPARE(body->property("textFormat").toInt(), int(Qt::PlainText));
    auto *file = visualChild(app.win->contentItem(), "liveFile-1");
    QVERIFY(file);
    QTRY_COMPARE(file->height(),46.);
    QVERIFY(app.win->property("connected").toBool());
    QCOMPARE(app.ids(), sample);
    QTRY_VERIFY(app.item("liveStar")->isVisible());
    QCOMPARE(app.item("liveStar")->width(), 36);
    app.providers.poll();
    QTRY_VERIFY(app.item("liveStopSync")->isVisible());
    QTRY_COMPARE(app.item("liveProgress")->property("text").toString(), QString("Checked 42 headers"));
    app.click("liveStopSync");
    QTRY_VERIFY(!app.providers.busy() && app.item("liveStar")->isVisible());
    QVERIFY(body->property("text").toString().contains("Review"));
    QTest::keyClick(app.win, Qt::Key_S);
    QTRY_VERIFY(app.item("liveStar")->property("filled").toBool());
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("starred")));
    QCOMPARE(app.ids(), sample);
    app.click("liveLabel");
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.item("liveChip")->isVisible());
    QCOMPARE(app.item("liveChip")->property("name").toString(),QString("Studio"));
    QCOMPARE(app.item("liveReply")->height(),48.);
    app.click("liveAddresses");
    QTRY_VERIFY(app.item("liveAddressDetails")->isVisible());
    QVERIFY(app.item("liveAddressDetails")->property("text").toString().contains("studio@example.invalid"));
    app.click("liveAddresses");
    capture("Main");
    app.win->setProperty("manualPrivacy", true);
    QTRY_VERIFY(app.popupVisible("privacyMask"));
    QVERIFY(visualChild(app.item("revealMail")->window()->contentItem(), "maskedSubject"));
    capture("Privacy");
    app.win->setProperty("manualPrivacy", false);
    QTRY_VERIFY(!app.popupVisible("privacyMask"));
    // Message actions start at the pane boundary, search ends the row.
    const auto x = [&](const char *name) { return app.item(name)->mapToScene({}).x(); };
    QVERIFY(x("liveSync") < x("liveArchive") && x("liveUnread") < x("liveArchive"));
    QCOMPARE(x("liveArchive"), body->mapToScene({}).x() - 8);
    QVERIFY(x("liveToolbarReply") < x("liveMore") && x("liveMore") < x("liveSearch"));
    QCOMPARE(app.item("liveSearch")->width(), 240.);
    QVERIFY(app.item("liveDate")->isVisible());
    const auto wide = app.win->size();
    for (const int width : {900, 1120}) {
      app.win->resize(width, 800);
      QTRY_VERIFY(list->width() < 400 && app.item("liveSearch")->isVisible());
      auto *search = app.item("liveSearch");
      QTest::qWait(100); // Let the layout settle, so a late overflow fails.
      QVERIFY(x("liveMore") + 36 <= x("liveSearch"));
      QVERIFY(x("liveSearch") + search->width() <= app.win->width() - 16);
      QVERIFY(search->width() >= 96);
      capture(QString("Main-%1").arg(width));
    }
    app.win->resize(wide);
    app.win->setProperty("readerPosition", "bottom");
    QTRY_VERIFY(list->width() > 800);
    capture("Main-Bottom");
    app.win->setProperty("readerPosition", "right");
    QTRY_VERIFY(list->width() < 400);
    app.click("liveMore");
    QTRY_VERIFY(app.popupVisible("liveMoreMenu"));
    capture("Main-More");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("liveMoreMenu"));
#ifdef PLUNDER_WEBENGINE
    auto *check = app.item("liveCheckHtml");
    QVERIFY(check && check->isVisible());
    QVERIFY(check->mapToScene({}).y() < body->mapToScene({}).y());
    app.click("liveCheckHtml");
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("checked-lab")) && !app.providers.busy());
    auto *notice = app.item("liveProblem");
    QTRY_VERIFY(notice->isVisible());
    QVERIFY(notice->property("text").toString().contains("No displayable HTML"));
    const auto listTop = list->mapToScene({});
    const auto bodyTop = body->mapToScene({});
    QFile missingHtml(app.dir.filePath("missing-html"));
    QVERIFY(missingHtml.open(QIODevice::WriteOnly));
    missingHtml.close();
    for (int attempt = 0; attempt < 2; ++attempt) {
      app.click("liveCheckHtml");
      QTRY_VERIFY(!app.providers.busy() && notice->property("warning").toBool());
      QCOMPARE(list->mapToScene({}), listTop);
      QCOMPARE(body->mapToScene({}), bodyTop);
    }
    QVERIFY(missingHtml.remove());
    QTRY_VERIFY(notice->property("text").toString().contains("×2"));
    QVERIFY(notice->property("text").toString().contains("HTML unavailable"));
    capture("Html-Error");
    const auto originalSize = app.win->size();
    app.win->resize(640, 680);
    QTRY_VERIFY(!list->isVisible() && notice->width() <= 592);
    QTRY_VERIFY(notice->height() >= 56 && notice->mapToScene({}).x() >= 24);
    capture("Html-Error-Compact");
    app.win->resize(originalSize);
    QTRY_VERIFY(list->isVisible());
    for (int i = 1; i <= 5; ++i)
      QVERIFY(QMetaObject::invokeMethod(notice, "post", Q_ARG(QVariant, QString::number(i)), Q_ARG(QVariant, true)));
    QCOMPARE(notice->property("overflow").toInt(), 3);
    for (int i = 0; i < 3; ++i) {
      if (i) QTRY_COMPARE(notice->property("text").toString(), QString::number(i));
      app.click("dismissFeedback");
    }
    QTRY_VERIFY(!notice->isVisible());
    QVERIFY(body->property("text").toString().contains("Review"));
#endif
    QTRY_VERIFY(!app.providers.busy());
    app.choose("liveFollowUp");
    QTRY_VERIFY(app.popupVisible("liveFollowUpSheet"));
    app.item("trackWaiting")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Space);
    capture("Live-Follow-Up");
    auto *command = app.item("followUpCommand");
    QVERIFY(command && command->isVisible());
    command->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(command->property("currentIndex").toInt(), 1);
    QTRY_VERIFY(!app.item("trackWaiting")->isVisible());
    QVERIFY(!QFile::exists(app.dir.filePath("reminder")));
    capture("Track-Travel");
    app.click("liveSetReminder");
    QFile reminder(app.dir.filePath("reminder"));
    QTRY_VERIFY(reminder.exists() && !app.providers.busy());
    QTRY_COMPARE(app.item("liveProblem")->property("text").toString(), QString("Follow-ups updated"));
    app.click("dismissFeedback");
    QTRY_VERIFY(!app.item("liveProblem")->isVisible());
    QVERIFY(reminder.open(QIODevice::ReadOnly));
    const auto schedule = QJsonDocument::fromJson(reminder.readAll()).object();
    QVERIFY(schedule["waiting"].toBool());
    QVERIFY(schedule["approved"].toBool());
    QCOMPARE(schedule["command"].toObject()["id"].toString(), QString("track-travel"));
    QCOMPARE(schedule["command"].toObject()["route"].toString(), QString("local"));
    QCOMPARE(schedule["scope"].toString(), QString("reviewed"));
    QCOMPARE(schedule["id"].toString(), QString("remote-1"));
    QCOMPARE(schedule["generation"].toString(), QString("v1"));
    QVERIFY(schedule["due"].toInteger() > QDateTime::currentSecsSinceEpoch() + 3500);
    app.choose("liveMacros");
    QTRY_VERIFY(app.popupVisible("macroSheet") && app.item("macroNew")->isEnabled());
    app.click("macroNew");
    QTRY_VERIFY(app.item("macroName")->isVisible());
    app.item("macroName")->setProperty("text", "Sort");
    app.click("macroAdd");
    app.item("macroAction")->setProperty("currentIndex", 8);
    app.click("macroAdd");
    QTRY_VERIFY(app.item("macroSave")->isEnabled());
    capture("Record-Macro");
    app.click("macroSave");
    QTRY_VERIFY(app.item("macroRun")->isVisible() && app.item("macroRun")->isEnabled());
    QFile recording(app.dir.filePath("recording"));
    QVERIFY(recording.open(QIODevice::ReadOnly));
    const auto saved = QJsonDocument::fromJson(recording.readAll()).object()["macro"].toObject();
    QCOMPARE(saved["name"].toString(), QString("Sort"));
    QCOMPARE(saved["steps"].toArray().first().toString(), QString("studio"));
    QCOMPARE(saved["steps"].toArray().size(), 2);
    QCOMPARE(app.item("macroRun")->property("text").toString(), QString("Apply server changes"));
    QFile replay(app.dir.filePath("replay"));
    QVERIFY(!replay.exists());
    capture("Review-Macro");
    app.click("macroRun");
    QTRY_VERIFY(replay.exists() && !app.providers.busy());
    QVERIFY(replay.open(QIODevice::ReadOnly));
    const auto run = QJsonDocument::fromJson(replay.readAll()).object();
    QCOMPARE(run["macro"].toObject(), saved);
    QVERIFY(run["approved"].toBool());
    QVERIFY(run["approvedProvider"].toBool());
    QCOMPARE(run["id"].toString(), QString("remote-1"));
    QTRY_VERIFY(!app.popupVisible("macroSheet") && !app.providers.busy());
    app.choose("liveSnooze");
    QTRY_VERIFY(app.popupVisible("liveSnoozeMenu"));
    QTest::keyClick(app.win,Qt::Key_Return);
    QFile snoozed(app.dir.filePath("snoozed"));
    QTRY_VERIFY(snoozed.exists() && !app.providers.busy());
    QVERIFY(snoozed.open(QIODevice::ReadOnly));
    const auto request=QJsonDocument::fromJson(snoozed.readAll()).object();
    QCOMPARE(request["action"].toString(),QString("snooze"));
    QCOMPARE(request["id"].toString(),QString("remote-1"));
    QVERIFY(request["due"].toInteger()>QDateTime::currentSecsSinceEpoch()+3500);
    auto *field = app.item("liveSearch");
    field->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_S);
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(field->property("text").toString(), QString("se"));
    QVERIFY(!app.providers.busy());
    app.click("liveUnread");
    QTRY_VERIFY(!app.providers.busy());
    QFile filter(app.dir.filePath("filter"));
    QVERIFY(filter.open(QIODevice::ReadOnly));
    QCOMPARE(filter.readAll().trimmed(), QByteArray(R"({"folder":"all","offset":0,"query":"se","unread":true})"));
    filter.close();
    app.choose("smartFolders");
    auto *smartName = app.item("smartName");
    QTRY_VERIFY(smartName->hasActiveFocus());
    smartName->setProperty("text", "Proofs");
    QCOMPARE(app.item("smartSearch")->property("text").toString(),QString("se"));
    app.item("smartSearch")->setProperty("text","subject:proof");
    app.click("previewSmart");
    QTRY_COMPARE(app.item("smartCount")->property("text").toString(), QString("Matches 1 message now"));
    QCOMPARE(field->property("text").toString(),QString("se"));
    app.item("smartSearch")->setProperty("text","se");
    smartName->forceActiveFocus(Qt::TabFocusReason);
    if (const auto dir=qEnvironmentVariable("PLUNDER_LIVE_CAPTURE"); !dir.isEmpty()) {
      QTest::qWait(120);
      const auto center=app.win->contentItem()->boundingRect().center().toPoint();
      QVERIFY(app.win->grabWindow().copy(QRect(center-QPoint(400,340),QSize(800,680))).save(dir+"/Smart-Folder.png"));
    }
    // Both saving a folder and closing a composer refresh accounts before
    // posting the headers request. Busy can be false between the two.
    QSignalSpy refreshAfterSave(&app.providers, &ProviderSetup::mailReady);
    QTest::keyClick(app.win,Qt::Key_Return);
    QTRY_VERIFY(headersReady(refreshAfterSave, "lab"));
    QTRY_VERIFY(!smartName->isVisible() && !app.providers.busy());
    snoozed.close();
    QVERIFY(snoozed.open(QIODevice::ReadOnly));
    auto savedSearch=QJsonDocument::fromJson(snoozed.readAll()).object();
    QCOMPARE(savedSearch["action"].toString(),QString("smart-folder"));
    QCOMPARE(savedSearch["name"].toString(),QString("Proofs"));
    QVERIFY(savedSearch["unread"].toBool());
    QTRY_VERIFY(app.item("smartFolders")->isEnabled());
    app.choose("smartFolders");
    QTRY_VERIFY(smartName->hasActiveFocus());
    auto *savedFolder=visualChild(app.win->contentItem(),"openSmart-0");
    QVERIFY(savedFolder && savedFolder->isEnabled());
    savedFolder->forceActiveFocus();
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_COMPARE(field->property("text").toString(),QString("Studio"));
    QTRY_VERIFY(!app.providers.busy());
    QTRY_VERIFY(app.item("liveReplyAll")->isVisible());
    app.click("liveReplyAll");
    QTRY_VERIFY(app.item("draftBody")->isVisible());
    QCOMPARE(app.item("draftTo")->property("text").toString(), QString("maya@example.invalid"));
    QCOMPARE(app.item("draftCc")->property("text").toString(), QString("studio@example.invalid"));
    QTRY_COMPARE(app.item("connectedIdentity")->property("currentText").toString(), QString("alias@example.invalid"));
    auto *reply=app.item("draftBody");
    QTRY_VERIFY(reply->hasActiveFocus() && app.item("showQuote")->isVisible());
    QVERIFY(reply->property("text").toString().isEmpty());
    QTest::keyClick(app.win,Qt::Key_X);
    capture("Reply-Inline");
    app.click("showBcc");
    QTRY_VERIFY(app.item("draftBcc")->hasActiveFocus());
    app.click("expandReply");
    QTRY_VERIFY(app.item("draftSubject")->isVisible());
    app.click("showQuote");
    QTRY_VERIFY(reply->property("text").toString().startsWith("x\n\n> Here are"));
    app.click("expandReply");
    QTRY_VERIFY(!app.item("draftSubject")->isVisible());
    QVERIFY(reply->property("text").toString().contains("> Here are"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.item("discardDraft")->isVisible());
    QSignalSpy refreshAfterDiscard(&app.providers, &ProviderSetup::mailReady);
    app.click("discardDraft");
    QTRY_VERIFY(headersReady(refreshAfterDiscard, "lab"));
    auto *syncButton = app.item("liveSync");
    QTRY_VERIFY(!app.item("draftBody")->isVisible() && !app.providers.busy() &&
                syncButton->isVisible() && syncButton->isEnabled());
    syncButton->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(app.item("liveProblem")->isVisible() && app.item("liveProblem")->property("warning").toBool());
    QCOMPARE(list->property("count").toInt(), 1);
    QVERIFY(body->property("text").toString().contains("Review"));
    list->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(!app.providers.busy());
    QVERIFY(!app.item("liveProblem")->isVisible());
    app.theme.setChoice("tokyo-night");
    app.win->resize(800, 1000);
    QTRY_VERIFY(!list->isVisible());
    QVERIFY(app.item("liveReaderMenu")->isVisible() && !app.item("liveSearch")->isVisible());
    QCOMPARE(app.item("liveBack")->property("text").toString(), QString("lab"));
    // Return put focus on the message, not on a control inside it.
    QVERIFY(app.item("liveArticle")->hasActiveFocus());
    capture("Omarchy-Reader");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus());
    capture("Omarchy-List");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QVERIFY(list->isVisible());
    app.call("navigate", "live:stars");
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QVERIFY(filter.open(QIODevice::ReadOnly));
    QCOMPARE(filter.readAll().trimmed(), QByteArray(R"({"folder":"stars","offset":0,"query":"","unread":false})"));
    filter.close();
    app.call("navigate", "live:archive");
    QTRY_COMPARE(list->property("count").toInt(), 2);
    QFile delay(app.dir.filePath("delay"));
    QVERIFY(delay.open(QIODevice::WriteOnly));
    delay.close();
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(QFileInfo::exists(app.dir.filePath("downloading")));
    QVERIFY(app.item("liveProgress")->isVisible());
    QTRY_COMPARE(app.item("liveProgress")->property("text").toString(), QString("Downloaded 32 KiB"));
    QCOMPARE(app.item("liveCancel")->property("text").toString(), QString("Cancel download"));
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.providers.busy() && list->hasActiveFocus());
    app.win->resize(1440, 1024);
    QTRY_VERIFY(list->width() < 400);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.providers.busy());
    QTest::keyClick(app.win, Qt::Key_J);
    QTRY_COMPARE(body->property("text").toString(), "Cached text");
    app.win->resize(1100, 800);
    auto *refresh = app.item("liveCheckHtml");
    QVERIFY(refresh && refresh->isVisible());
#ifdef PLUNDER_WEBENGINE
    QCOMPARE(refresh->property("text").toString(), "Check for HTML…");
#else
    QCOMPARE(refresh->property("text").toString(), "Check for attachments…");
#endif
    refresh->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(body->property("text").toString(), "Second account");
    QVERIFY(!refresh->isVisible());
    auto *news=app.item("connectedNewsletter");
    QTRY_VERIFY(news->isVisible() && !body->isVisible());
    app.win->resize(1100,800);
    app.theme.setChoice("mac-dark");
#ifdef PLUNDER_WEBENGINE
    if (!qEnvironmentVariableIsSet("QTWEBENGINE_DISABLE_SANDBOX") &&
        !qgetenv("QTWEBENGINE_CHROMIUM_FLAGS").contains("--no-sandbox") &&
        !qEnvironmentVariableIsSet("QTWEBENGINE_REMOTE_DEBUGGING")) {
      QVERIFY(app.providers.htmlProfile());
      QVERIFY(app.providers.htmlProfile()->property("offTheRecord").toBool());
      QTRY_VERIFY(visualChild(news, "mailWebView"));
      auto *web = visualChild(news, "mailWebView");
      QTRY_VERIFY_WITH_TIMEOUT(web->property("ready").toBool(), 15000);
      QVERIFY(web->property("url").toUrl().scheme() == "plunder-mail");
      QTRY_VERIFY(web->width() > 100 && web->height() > 80);
      const auto painted = [&] {
        const auto frame = app.win->grabWindow();
        const auto scale = frame.devicePixelRatio();
        const auto area = web->mapRectToScene(web->boundingRect()).adjusted(3, 3, -3, -3);
        const auto pixels = QRectF(area.topLeft() * scale, area.size() * scale).toRect().intersected(frame.rect());
        int dark = 0;
        for (int y = pixels.top(); y <= pixels.bottom(); ++y)
          for (int x = pixels.left(); x <= pixels.right(); ++x)
            if (frame.pixelColor(x, y).lightness() < 100 && ++dark > 300)
              return true;
        return false;
      };
      QTRY_VERIFY_WITH_TIMEOUT(painted(), 5000);
      QTRY_VERIFY(web->height() > 800);
      const QPointF start = web->mapToScene({30, 110});
      QTest::wheelEvent(app.win, start, {0, -120}, {0, -65});
      QTRY_VERIFY(web->mapToScene({30, 110}).y() < start.y() - 20);
      QTest::wheelEvent(app.win, start, {0, 240});
      QTRY_COMPARE(web->mapToScene({30, 110}).y(), start.y());
      QTRY_VERIFY(web->property("contentsSize").toSizeF().height() > web->height());
      // Keep native momentum deltas while scrolling toward WebEngine.
      const auto swipe = [&](Qt::ScrollPhase phase, int pixels) {
        QTest::wheelEvent(app.win, start, {0, -120}, {0, pixels}, Qt::NoModifier, phase);
      };
      swipe(Qt::ScrollBegin, -30);
      swipe(Qt::ScrollUpdate, -200);
      const auto beforeCoast = web->mapToScene({}).y();
      swipe(Qt::ScrollMomentum, -190);
      QTRY_VERIFY(web->mapToScene({}).y() < beforeCoast && web->mapToScene({}).y() < 90);
      // Cross into the oversized page during this same momentum phase.
      swipe(Qt::ScrollMomentum, -120);
      swipe(Qt::ScrollMomentum, -120);
      swipe(Qt::ScrollEnd, -1);
      QTRY_VERIFY(web->property("scrollPosition").toPointF().y() > 0);
      const auto inner = web->property("scrollPosition").toPointF().y();
      QTest::wheelEvent(app.win, start, {0, -240});
      QTRY_VERIFY(web->property("scrollPosition").toPointF().y() > inner);
      QTest::wheelEvent(app.win, start, {0, 1440});
      QTRY_COMPARE(web->property("scrollPosition").toPointF().y(), 0.);
      QTest::wheelEvent(app.win, start, {0, 1440});
      QTRY_COMPARE(web->mapToScene({30, 110}).y(), start.y());
    }
#endif
    capture("Html-Dark");
    if (app.providers.htmlProfile()) {
      const auto requestPath = app.dir.filePath("image-request");
      QVERIFY(!QFileInfo::exists(requestPath));
      QPointer<QQuickItem> beforeImages = visualChild(news, "mailWebView");
      auto *once = visualChild(news, "showImagesOnce");
      QVERIFY(once && once->isVisible());
      once->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_VERIFY(QFileInfo::exists(requestPath) && !app.providers.busy());
      QFile approval(requestPath);
      QVERIFY(approval.open(QIODevice::ReadOnly));
      const auto request = QJsonDocument::fromJson(approval.readAll()).object();
      QCOMPARE(request["generation"].toString(), QString("v1"));
      QCOMPARE(request["id"].toString(), QString("remote-1"));
      QVERIFY(request["once"].toBool() && request["blockPixels"].toBool());
      approval.close();
      QVERIFY(approval.remove());
      QVERIFY(app.providers.blockImages() && app.providers.blockPixels());
      QTRY_VERIFY_WITH_TIMEOUT(hasFixtureImage(app.win), 5000);
      QVERIFY(beforeImages && visualChild(news, "mailWebView") == beforeImages);
      capture("Html-Once");
#if defined(Q_OS_LINUX) && defined(PLUNDER_WEBENGINE)
      // Some touchpads send a phased swipe with no native momentum events.
      auto *sheet = visualChild(news, "mailWebView");
      QVERIFY(sheet);
      QTRY_VERIFY(sheet->height() > 1000 && sheet->height() < 4096);
      const auto point = sheet->mapToScene({30, 40});
      const auto gesture = [&](Qt::ScrollPhase phase, int pixels) {
        QTest::wheelEvent(app.win, point, {0, -120}, {0, pixels}, Qt::NoModifier, phase);
      };
      gesture(Qt::ScrollBegin, -5);
      gesture(Qt::ScrollUpdate, -40);
      gesture(Qt::ScrollUpdate, -40);
      gesture(Qt::ScrollEnd, -1);
      const auto released = sheet->mapToScene({}).y();
      QTRY_VERIFY_WITH_TIMEOUT(sheet->mapToScene({}).y() < released - 10, 500);
      gesture(Qt::ScrollBegin, -1);
      const auto stopped = sheet->mapToScene({}).y();
      QTest::qWait(80);
      QCOMPARE(sheet->mapToScene({}).y(), stopped);
      gesture(Qt::ScrollUpdate, -30);
      gesture(Qt::ScrollMomentum, -20);
      gesture(Qt::ScrollEnd, -1);
      const auto nativeEnd = sheet->mapToScene({}).y();
      QTest::qWait(80);
      QCOMPARE(sheet->mapToScene({}).y(), nativeEnd);
      QTest::wheelEvent(app.win, point, {0, 2880});
      QTRY_COMPARE(sheet->mapToScene({30, 40}).y(), point.y());
#endif
      // Preferences refreshes accounts on open. Toggle the policy while
      // that request still owns the provider process.
      QFile holdStatus(app.dir.filePath("hold-status"));
      QVERIFY(holdStatus.open(QIODevice::WriteOnly));
      holdStatus.close();
      app.click("imagePrivacy");
      auto *images = app.item("blockRemoteImages");
      QTRY_VERIFY(images && images->isVisible() && images->isEnabled());
      capture("Prefs-Privacy");
      images->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_VERIFY(!app.providers.blockImages());
      QVERIFY(app.providers.busy());
      QVERIFY(holdStatus.remove());
      QTRY_VERIFY(QFileInfo::exists(requestPath) && !app.providers.busy());
      QVERIFY(approval.open(QIODevice::ReadOnly));
      QCOMPARE(QJsonDocument::fromJson(approval.readAll()).object()["once"], QJsonValue(false));
      approval.close();
      auto *pixels = app.item("blockTrackingPixels");
      pixels->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_VERIFY(!app.providers.blockPixels());
      ProviderSetup reopened(app.dir.path(), runner.fileName());
      QVERIFY(!reopened.blockImages() && !reopened.blockPixels());
      app.providers.setImagePolicy(true, true);
      QTest::keyClick(app.win, Qt::Key_Escape);
      QTRY_VERIFY(!images->isVisible() && !app.providers.busy());
      QTRY_VERIFY(visualChild(news, "showImagesOnce") && visualChild(news, "showImagesOnce")->isVisible());
      QTRY_VERIFY(!hasFixtureImage(app.win));
    }
    auto *toggle=visualChild(news,"togglePlain");
    QVERIFY(toggle);
    toggle->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win,Qt::Key_Space);
    QTRY_VERIFY(body->isVisible());
    if (app.providers.htmlProfile()) {
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_VERIFY(!body->isVisible());
      QTRY_VERIFY(visualChild(news, "mailWebView"));
      auto *web = visualChild(news, "mailWebView");
      QTRY_VERIFY(web->property("ready").toBool());
      // Deliberately bypass the view's expected URL check. Even a top-level
      // navigation must fail at the profile interceptor, before any socket.
      QTcpServer listener;
      QVERIFY(listener.listen(QHostAddress::LocalHost));
      QSignalSpy connections(&listener, &QTcpServer::newConnection);
      const QUrl probe(QString("http://127.0.0.1:%1/").arg(listener.serverPort()));
      QVERIFY(web->setProperty("documentUrl", probe));
      QTRY_VERIFY(body->isVisible());
      QCOMPARE(connections.count(), 0);
      QCOMPARE(body->property("text").toString(), QString("Second account"));
    }
    QVERIFY(!app.item("liveStar")->isVisible());
    app.win->resize(1100, 500);
    auto *article = app.item("liveArticle");
    article->forceActiveFocus(Qt::TabFocusReason);
    const auto at = [article] { return article->property("contentY").toDouble(); };
    QTest::keyClick(app.win, Qt::Key_End);
    const auto end = at();
    QCOMPARE(end, qMax(0., article->property("contentHeight").toDouble() - article->height()));
    QTest::keyClick(app.win, Qt::Key_Home);
    QCOMPARE(at(), 0.);
    if (end > 0) {
      QTest::keyClick(app.win, Qt::Key_Space);
      QVERIFY(at() > 0);
      QTest::keyClick(app.win, Qt::Key_PageUp);
      QCOMPARE(at(), 0.);
    }
    app.win->resize(1100, 800);
    app.call("preferences");
    QTRY_VERIFY(app.item("demoMode")->isVisible() && !app.providers.busy());
    app.click("demoMode");
    QTRY_VERIFY(!list->isVisible());
    QCOMPARE(app.ids(), sample);
    app.call("preferences");
    QTRY_VERIFY(app.item("demoMode")->isVisible() && !app.providers.busy());
    app.click("demoMode");
    QTRY_VERIFY(list->isVisible() && !app.providers.busy());
    QTRY_COMPARE(list->property("count").toInt(), 1);
    app.win->hide();
    QTRY_VERIFY(body->property("text").toString().isEmpty());
    QCOMPARE(list->property("count").toInt(), 0);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void accountPreferences() {
    Desktop other, app;
    QVERIFY(other.open());
    other.call("compose", false);
    auto *from = other.item("draftAccount");
    QTRY_VERIFY(from->isVisible());
    other.item("draftBody")->setProperty("text", "Unsent");
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    app.call("preferences");
    auto *name = app.item("accountName");
    QTRY_VERIFY(name->isVisible());
    QTRY_COMPARE(name->property("text").toString(), QString("Work"));
    QTest::keyClick(app.win, Qt::Key_Tab);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(name->property("text").toString(), QString("Personal"));
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ShiftModifier);
    QTRY_VERIFY(app.win->activeFocusItem() && app.win->activeFocusItem()->objectName() == "preferences-work");
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_COMPARE(name->property("text").toString(), QString("Work"));
    name->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(app.win, Qt::Key_X);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(from->property("currentText").toString(), QString("x"));
    app.item("accountColor")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(app.item("accountColor")->property("hue").toString(), QString("purple"));
    app.item("defaultSender")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(other.win->property("state").value<QJSValue>().property("defaultSender").toString(), QString("personal"));
    app.click("accountUnified");
    QTRY_COMPARE(other.current("accountId").toString(), QString("personal"));
    QCOMPARE(from->property("currentText").toString(), QString("x"));
    QCOMPARE(other.item("draftBody")->property("text").toString(), QString("Unsent"));
    QProcess cli;
    cli.start(QCoreApplication::applicationDirPath() + "/plunder", {"--json", "list"});
    QVERIFY(cli.waitForFinished());
    auto messages = QJsonDocument::fromJson(cli.readAllStandardOutput()).array();
    QVERIFY(!messages.isEmpty());
    for (const auto &message : messages)
      QCOMPARE(message.toObject()["accountId"].toString(), QString("personal"));
    app.win->resize(640, 480);
    QTRY_VERIFY(name->mapToScene(QPointF()).x() < 150);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    app.call("compose", false);
    QTRY_COMPARE(app.item("draftAccount")->property("currentText").toString(), QString("Personal"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
    QVERIFY2(other.errors.isEmpty(), qPrintable(other.errors.join('\n')));
  }

  void archiveAndRestoreKeepTheMailRole() {
    Desktop app;
    QVERIFY(app.open());
    app.call("navigate", "sent");
    QTRY_COMPARE(app.current("id").toInt(), 14);
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_COMPARE(app.ids(), QStringList());
    app.call("navigate", "archive");
    QTRY_COMPARE(app.ids(), QStringList({"14", "15"}));
    QCOMPARE(app.current("id").toInt(), 14);
    QCOMPARE(app.item("archive")->property("text").toString(), QString("Restore"));
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_COMPARE(app.ids(), QStringList({"15"}));
    app.call("navigate", "sent");
    QTRY_COMPARE(app.ids(), QStringList({"14"}));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void recoveryCopySurvivesEditorLoss() {
    Desktop observer;
    QVERIFY(observer.open());
    {
      Desktop app;
      QVERIFY(app.open());
      app.win->resize(800, 680);
      app.call("compose", false);
      QTRY_VERIFY(app.item("draftBody")->isVisible());
      app.item("draftBody")->setProperty("text", "unfinished sample");
      auto *status = app.item("draftStatus");
      QVERIFY(status);
      QTRY_COMPARE(status->property("text").toString(), QString("Recovery copy saved"));
      QVERIFY(!plunder({"show", "work:16"}));
      app.item("draftBody")->setProperty("text", "newest sample");
      QTRY_COMPARE(status->property("text").toString(), QString("Recovery copy saved"));
      QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
      // Destroy the editor without a normal close or an explicit save.
    }
    QTRY_VERIFY(plunder({"show", "work:16"}));
    QTRY_COMPARE(observer.win->property("state").value<QJSValue>()
                     .property("messages").property(0).property("id").toInt(), 16);
    observer.call("navigate", "drafts");
    QTRY_COMPARE(observer.current("body").toString(), QString("newest sample"));
    QVERIFY(!plunder({"show", "work:17"}));
    QVERIFY2(observer.errors.isEmpty(), qPrintable(observer.errors.join('\n')));
  }

  void closingAsksAboutUnsavedDraft() {
    const auto quits = QGuiApplication::quitOnLastWindowClosed();
    QGuiApplication::setQuitOnLastWindowClosed(false);
    Desktop app;
    QVERIFY(app.open());
    QTRY_VERIFY(app.win->property("canRestartForUpdate").toBool());
    app.call("compose", true);
    QTRY_VERIFY(app.item("draftBody")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_J);
    QTRY_COMPARE(app.item("draftStatus")->property("text").toString(),
                 QString("Recovery copy saved"));
    QVERIFY(!app.win->property("canRestartForUpdate").toBool());
    app.click("minimizeDraft");
    QTRY_VERIFY(app.item("resumeDraft")->isVisible());
    QVERIFY(!app.win->property("canRestartForUpdate").toBool());
    app.win->resize(640, 480);
    QTRY_VERIFY(app.item("resumeDraft")->mapToScene({}).x() + app.item("resumeDraft")->width() <= 640);
    app.click("resumeDraft");
    QTRY_VERIFY(app.item("draftBody")->hasActiveFocus());
    QCOMPARE(app.item("draftBody")->property("text").toString(), "j");
    app.click("minimizeDraft");
    QTRY_VERIFY(app.item("resumeDraft")->isVisible());
    app.win->close();
    QVERIFY(app.win->isVisible());
    QTRY_VERIFY(app.popupVisible("confirmDiscard"));
    // Keep editing has visible focus and leaves the text alone.
    QTRY_VERIFY(app.item("keepEditing")->property("visualFocus").toBool());
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.popupVisible("confirmDiscard"));
    QCOMPARE(app.item("draftBody")->property("text").toString(), QString("j"));
    app.win->close();
    QTRY_VERIFY(app.popupVisible("confirmDiscard"));
    QTRY_VERIFY(!app.item("draftBody")->hasActiveFocus());
    app.click("discardDraft");
    QTRY_VERIFY(!app.win->isVisible());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
    QGuiApplication::setQuitOnLastWindowClosed(quits);
  }

  void lateDetailCannotReplaceNewSelection() {
    service.reset();
    qputenv("PLUNDER_FAKE_DELAY_MS", "600");
    const bool started = service.emplace().start();
    qunsetenv("PLUNDER_FAKE_DELAY_MS");
    QVERIFY(started);
    Desktop app;
    QVERIFY(app.open());
    QTRY_VERIFY(app.win->property("loaded").toBool());
    auto *backend = app.win->findChild<QObject *>("mailbox");
    QVERIFY(backend);
    QSignalSpy replies(backend, SIGNAL(detail(uint,QString)));
    QVERIFY(replies.isValid());
    app.call("openRow", 2);
    QCOMPARE(app.current("accountId").toString(), QString("work"));
    QCOMPARE(app.current("id").toInt(), 3);
    const int token = app.win->property("detailToken").toInt();
    QTRY_VERIFY(app.win->property("detailToken").toInt() > token);
    QVERIFY(!app.current("body").isValid());
    QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.current("id").toInt(), 3);
    QTRY_VERIFY(app.current("body").toString().startsWith("Are you free"));
    QCOMPARE(replies.count(), 1);
    QTRY_COMPARE(replies.count(), 2);
    QVERIFY(replies.last().at(1).toString().contains("weekly digest"));
    QVERIFY(app.current("body").toString().startsWith("Are you free"));
    QVERIFY(!app.win->property("detailFailed").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void restoreMailTabs() {
    Desktop app;
    QVERIFY(app.open());
    app.win->setProperty("readerPosition", "bottom");
    QTest::keyClick(app.win, Qt::Key_T, Qt::ControlModifier);
    app.call("navigate","archive");
    app.win->setProperty("readerPosition", "right");
    app.call("setQuery", "private query");
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_COMPARE(app.win->property("view").toString(), "inbox");
    QCOMPARE(app.win->property("readerPosition").toString(), "bottom");
    QFile file(app.settingsPath);
    QVERIFY(file.open(QIODevice::ReadOnly));
    QVERIFY(!file.readAll().contains("private query"));
    Desktop other;
    other.settingsPath = app.settingsPath;
    QVERIFY(other.open());
    QTRY_COMPARE(other.win->property("readerPosition").toString(), "bottom");
    QTest::keyClick(other.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_COMPARE(other.win->property("view").toString(), "archive");
    QCOMPARE(other.win->property("readerPosition").toString(), "right");
    QCOMPARE(other.win->property("query").toString(), "");
    if (const auto path = qEnvironmentVariable("PLUNDER_TAB_CAPTURE"); !path.isEmpty()) {
      other.theme.setChoice("light");
      QTest::qWait(150);
      QVERIFY(other.win->grabWindow().save(path));
    }
    QTest::mouseClick(other.win, Qt::BackButton, {}, QPoint(420,20));
    QTRY_COMPARE(other.win->property("view").toString(), "inbox");
    QTest::mouseClick(other.win, Qt::ForwardButton, {}, QPoint(420,20));
    QTRY_COMPARE(other.win->property("view").toString(), "archive");
    QTest::keyClick(other.win, Qt::Key_W, Qt::ControlModifier | Qt::ShiftModifier);
    QTRY_COMPARE(other.win->property("view").toString(), "inbox");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\\n")));
    QVERIFY2(other.errors.isEmpty(), qPrintable(other.errors.join("\\n")));
  }

  void paletteModes() {
    Desktop app;
    app.theme.setChoice("light");
    QVERIFY(app.open());
    app.call("openSearch");
    auto *field = app.item("searchText");
    QTRY_VERIFY(field->hasActiveFocus());
    field->setProperty("text", "winter");
    QTest::keyClick(app.win, Qt::Key_Tab);
    QTRY_VERIFY(app.item("paletteChoices")->isVisible());
    field->setProperty("text", "archive");
    QTRY_COMPARE(app.item("paletteChoices")->property("count").toInt(), 1);
    // Typing keeps focus in the field, so the choice Enter runs needs a ring.
    auto *choice = app.item("paletteChoices")->property("currentItem").value<QQuickItem *>();
    QVERIFY(choice && choice->property("ringed").toBool());
    QCOMPARE(choice->property("glyph").toString(), "archive");
    QCOMPARE(app.item("paletteModes")->height(), 36);
    if (const auto path = qEnvironmentVariable("PLUNDER_PALETTE_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(path));
    }
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.ids().size(), 10);
    app.call("openSearch");
    QTRY_VERIFY(field->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Tab);
    QTest::keyClick(app.win, Qt::Key_Tab);
    field->setProperty("text", "archive");
    QTRY_COMPARE(app.item("paletteChoices")->property("count").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.win->property("view").toString(), "archive");
    QCOMPARE(app.win->property("query").toString(), "");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void bodySearchDoesNotPopulateHeaders() {
    Desktop app;
    QVERIFY(app.open());
    app.call("setQuery", "send it to print");
    QTRY_COMPARE(app.ids(), QStringList({"1"}));
    const auto row = app.win->property("rows").value<QJSValue>().property(0);
    QVERIFY(row.property("body").isUndefined());
    QVERIFY(row.property("earlier").isUndefined());
    QTRY_VERIFY(app.current("body").toString().contains("send it to print"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void optimisticEdits() {
    service.reset();
    qputenv("PLUNDER_FAKE_EDIT_DELAY_MS", "400");
    const bool started = service.emplace().start();
    qunsetenv("PLUNDER_FAKE_EDIT_DELAY_MS");
    QVERIFY(started);
    Desktop app;
    QVERIFY(app.open());
    auto pending = [&] { return app.win->property("pendingCount").toInt(); };
    const bool starred = app.current("starred").toBool();
    QTest::keyClick(app.win, Qt::Key_S);
    QCOMPARE(app.current("starred").toBool(), !starred);
    QCOMPARE(pending(), 1);
    QVERIFY(plunder({"star", "work:1"}));
    QTRY_COMPARE(pending(), 0);
    QCOMPARE(app.current("starred").toBool(), !starred);

    const bool unread = app.current("unread").toBool();
    QVERIFY(QMetaObject::invokeMethod(app.win, "perform", Q_ARG(QVariant, "read"),
                                      Q_ARG(QVariant, QVariantMap())));
    QCOMPARE(app.current("unread").toBool(), !unread);
    QVERIFY(QMetaObject::invokeMethod(app.win, "perform", Q_ARG(QVariant, "read"),
                                      Q_ARG(QVariant, QVariantMap())));
    QCOMPARE(app.current("unread").toBool(), unread);
    QCOMPARE(pending(), 2);
    QTRY_COMPARE(pending(), 0);
    QCOMPARE(app.current("unread").toBool(), unread);

    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(app.current("id").toInt(), 2);
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(app.win->property("position").toInt(), 1);
    QCOMPARE(app.current("id").toInt(), 2);
    QTest::keyClick(app.win, Qt::Key_K);
    QCOMPARE(app.current("id").toInt(), 1);

    // A competing move must not inherit the queued Undo.
    QTest::keyClick(app.win, Qt::Key_E);
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    app.call("navigate", "archive");
    QVERIFY(app.ids().contains("1"));
    QVERIFY(plunder({"trash", "work:1"}));
    QTRY_COMPARE(pending(), 0);
    QTRY_VERIFY(!app.ids().contains("1"));
    QTRY_VERIFY(app.item("moveToast")->isVisible());
    QVERIFY(!app.item("toastUndo")->isVisible());
    app.call("navigate", "trash");
    QTRY_VERIFY(app.ids().contains("1"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void windowedNavigation() {
    service.reset();
    qputenv("PLUNDER_LARGE_SAMPLE", "1");
    const bool started = service.emplace().start();
    qunsetenv("PLUNDER_LARGE_SAMPLE");
    QVERIFY(started);
    Desktop app;
    QVERIFY(app.open());
    auto count = [&] { return app.win->property("rowCount").toInt(); };
    auto first = [&] {
      return app.win->property("state").value<QJSValue>().property("start").toInt();
    };
    QCOMPARE(count(), 267);
    QCOMPARE(app.ids().size(), 96);
    QCOMPARE(app.current("id").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_E);
    QCOMPARE(count(), 266);
    QCOMPARE(app.current("id").toInt(), 2);
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(count(), 267);
    QTRY_COMPARE(app.win->property("position").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_K);
    QCOMPARE(app.current("id").toInt(), 1);
    auto *list = app.item("conversations");
    QVERIFY(list);
    QTRY_VERIFY(app.win->property("loaded").toBool());
    QVERIFY(QMetaObject::invokeMethod(list, "positionViewAtEnd"));
    QTRY_VERIFY_WITH_TIMEOUT(first() > 100, 1500);
    QCOMPARE(app.current("id").toInt(), 1);
    app.call("openRow", 266);
    QTRY_COMPARE(app.current("id").toInt(), 227);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QVERIFY(plunder({"archive", "work:227"}));
    QTRY_COMPARE(count(), 266);
    QCOMPARE(app.win->property("position").toInt(), 265);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.current("id").toInt(), 227);
    QVERIFY(plunder({"undo"}));
    QTRY_COMPARE(count(), 267);
    QCOMPARE(app.win->property("position").toInt(), 266);
    // Keep personal:227 pinned while the viewport drops its restored neighbor.
    QTRY_VERIFY(first() > 100 && !app.win->property("pendingWindow").toBool());
    QVERIFY(QMetaObject::invokeMethod(list, "positionViewAtBeginning"));
    QTRY_COMPARE(first(), 0);
    // A transient first page can arrive while a delayed reveal scrolls
    // back to the end. Verify the viewport as well as the data window.
    QVERIFY(list->property("atYBeginning").toBool());
    QVERIFY(!app.win->property("pendingWindow").toBool());
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.current("id").toInt(), 227);
    QTest::keyClick(app.win, Qt::Key_K);
    QCOMPARE(app.win->property("position").toInt(), 265);
    // K changes the position immediately, but the header arrives asynchronously.
    QTRY_COMPARE(app.current("accountId").toString(), QString("work"));
    QCOMPARE(app.current("id").toInt(), 227);
    for (int i = 0; i < 115; ++i)
      QTest::keyClick(app.win, Qt::Key_K);
    QTRY_COMPARE(app.win->property("position").toInt(), 150);
    QTRY_COMPARE(app.current("id").toInt(), 169);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QVERIFY(list->hasActiveFocus());
    app.call("setQuery", "Window body 169");
    QTRY_COMPARE(count(), 2);
    QCOMPARE(app.current("accountId").toString(), QString("work"));
    QTest::keyClick(app.win, Qt::Key_J);
    app.call("setQuery", "");
    QTRY_COMPARE(count(), 267);
    QCOMPARE(app.win->property("position").toInt(), 150);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    app.call("navigate", "drafts");
    QTRY_COMPARE(count(), 2);
    QTRY_COMPARE(app.current("id").toInt(), 12);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void bulkChangesRefreshBothAccounts() {
    Desktop app;
    QVERIFY(app.open());
    const auto before = app.ids();
    QCOMPARE(before.count("3"), 2);
    QVERIFY(plunder({"bulk", "archive", "work:3", "personal:3"}));
    QTRY_COMPARE(app.ids().count("3"), 0);
    QCOMPARE(app.ids().size(), before.size() - 2);
    QVERIFY(plunder({"undo"}));
    QTRY_COMPARE(app.ids(), before);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void selectionFollowsAccountAcrossCliMoves() {
    Desktop app;
    QVERIFY(app.open());
    for (int i = 0; i < 3; ++i)
      QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(app.current("id").toInt(), 3);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QVERIFY(plunder({"archive", "work:3"}));
    QTRY_COMPARE(app.win->property("position").toInt(), 2);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QVERIFY(plunder({"undo"}));
    QTRY_COMPARE(app.win->property("position").toInt(), 3);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_COMPARE(app.current("id").toInt(), 5);
    app.call("navigate", "archive");
    QTRY_COMPARE(app.current("id").toInt(), 3);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void pendingSimulation() {
    Desktop app;
    app.theme.setChoice("light");
    QVERIFY(app.open());
    app.call("navigate","drafts");
    auto *list=app.item("pendingRows");
    auto queue = [&] {
      QTRY_VERIFY(app.item("draftSimulate")->isEnabled());
      app.click("draftSimulate");
      QTRY_VERIFY(app.popupVisible("pendingMail"));
      QTRY_VERIFY(app.item("queueSimulation")->isEnabled());
      app.click("queueSimulation");
      QTRY_COMPARE(list->property("count").toInt(), 1);
    };
    auto press = [&](const char *name) {
      auto *target = visualChild(app.win->contentItem(), name);
      QVERIFY(target);
      QTRY_VERIFY(target->isEnabled());
      target->forceActiveFocus(Qt::TabFocusReason);
      QTest::keyClick(app.win, Qt::Key_Space);
      QTRY_COMPARE(list->property("count").toInt(), 0);
      QTest::keyClick(app.win, Qt::Key_Escape);
      QTRY_VERIFY(!app.popupVisible("pendingMail"));
    };
    queue();
    if (const auto path=qEnvironmentVariable("PLUNDER_PENDING_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(150);
      QVERIFY(app.win->grabWindow().save(path));
    }
    press("undoSimulation");
    QCOMPARE(app.ids().size(),2);
    queue();
    press("simulateNow");
    QTRY_COMPARE(app.ids().size(),1);
    app.call("navigate","sent");
    QTRY_VERIFY(app.ids().contains("12"));
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\\n")));
  }

  void draftFormats() {
    Desktop app;
    app.theme.setChoice("light");
    QVERIFY(app.open());
    auto convert = [&](const QString &text, const QString &from, const QString &to) {
      return app.formats.convert(text, from, to);
    };
    for (const auto &from : {"rich", "plain", "markdown"})
      for (const auto &to : {"rich", "plain", "markdown"})
        QCOMPARE(convert("Hello", from, to), "Hello");
    const auto literal = QStringLiteral("**literal** [name](url) _x_ \\path");
    for (const auto &from : {"plain", "rich"})
      QCOMPARE(convert(convert(literal, from, "markdown"), "markdown", "plain"), literal);
    const auto address = QStringLiteral("Studio 7\nNorth Road\nLondon");
    for (const auto &from : {"plain", "rich"}) {
      const auto markdown = convert(address, from, "markdown");
      QCOMPARE(convert(markdown, "markdown", "plain"), address);
      QCOMPARE(convert(markdown, "markdown", "preview"), "Studio 7<br>North Road<br>London");
    }
    const auto markers = QStringLiteral("# Order\n---\n7. Sample\n+ Extra\n===\nA-1 2.5");
    for (const auto &from : {"plain", "rich"}) {
      const auto markdown = convert(markers, from, "markdown");
      QVERIFY(markdown.endsWith("A-1 2.5"));
      QCOMPARE(convert(markdown, "markdown", "plain"), markers);
    }
    const auto list = QStringLiteral("1. **First**\n2. Second\n\n- Last");
    QCOMPARE(convert(list, "markdown", "plain"), "1. First\n2. Second\n- Last");
    QCOMPARE(convert(list, "markdown", "rich"), "1. <b>First</b>\n2. Second\n- Last");
    QCOMPARE(convert(list, "markdown", "preview"), "1. <b>First</b><br>2. Second<br>- Last");
    const auto nested = QStringLiteral("- Parent\n    - **Child**\n- Next");
    QCOMPARE(convert(nested, "markdown", "plain"), "- Parent\n  - Child\n- Next");
    QCOMPARE(convert(nested, "markdown", "preview"),
             QStringLiteral("- Parent<br>\u00a0\u00a0- <b>Child</b><br>- Next"));
    QCOMPARE(convert("Use `a < b` here", "markdown", "preview"), QStringLiteral("Use <code>a\u00a0&lt;\u00a0b</code> here"));
    QCOMPARE(convert("`<img>`", "markdown", "preview"), "<code>&lt;img&gt;</code>");
    QCOMPARE(convert("`a < b`", "markdown", "plain"), "a < b");
    const auto code = QStringLiteral("```\n  a < b\n    c\n```");
    QCOMPARE(convert(code, "markdown", "preview"),
             QStringLiteral("<code>\u00a0\u00a0a\u00a0&lt;\u00a0b</code><br><code>\u00a0\u00a0\u00a0\u00a0c</code>"));
    QCOMPARE(convert(code, "markdown", "plain"), "  a < b\n    c");
    QCOMPARE(convert("    example", "markdown", "preview"), "<code>example</code>");
    QCOMPARE(convert("~~Old & gone~~", "markdown", "preview"), "<s>Old &amp; gone</s>");
    QCOMPARE(convert("~~Old~~", "markdown", "rich"), "Old");
    QCOMPARE(convert("<s>literal</s>", "rich", "preview"), "&lt;s&gt;literal&lt;/s&gt;");
    const auto tasks = QStringLiteral("- [x] **Sent**\n- [ ] Review\n- Other");
    QCOMPARE(convert(tasks, "markdown", "plain"), "- [x] Sent\n- [ ] Review\n- Other");
    QCOMPARE(convert(tasks, "markdown", "rich"), "- [x] <b>Sent</b>\n- [ ] Review\n- Other");
    QCOMPARE(convert(tasks, "markdown", "preview"), "- [x] <b>Sent</b><br>- [ ] Review<br>- Other");
    const auto quoted = QStringLiteral("> **First**  \n> Second\n\nReply");
    QCOMPARE(convert(quoted, "markdown", "plain"), "> First\n> Second\nReply");
    QCOMPARE(convert(quoted, "markdown", "rich"), "> <b>First</b>\n> Second\nReply");
    QCOMPARE(convert(quoted, "markdown", "preview"), "&gt; <b>First</b><br>&gt; Second<br>Reply");
    const auto image = QStringLiteral("See ![A & B](file:///tmp/hidden.png)");
    QCOMPARE(convert(image, "markdown", "preview"), "See A &amp; B");
    for (const auto &to : {"rich", "plain"})
      QCOMPARE(convert(image, "markdown", to), "See A & B");
    QCOMPARE(convert("[**See** notes](https://example.invalid/x) here", "markdown", "plain"),
             "See notes (https://example.invalid/x) here");
    const auto linked = QStringLiteral("[**See** notes](https://example.invalid/x?a=1&b=2) here");
    QCOMPARE(convert(linked, "markdown", "rich"),
             "<b>See</b> notes (https://example.invalid/x?a=1&b=2) here");
    QCOMPARE(convert("[local](file:///tmp/hidden) [user](https://user:pass@example.invalid)",
                     "markdown", "rich"), "local user");
    QCOMPARE(convert(linked, "markdown", "preview"),
             "<b>See</b> notes (https://example.invalid/x?a=1&amp;b=2) here");
    QCOMPARE(convert("<https://example.invalid>", "markdown", "preview"), "https://example.invalid");
    QCOMPARE(convert("[local](file:///tmp/hidden) [user](https://user:pass@example.invalid)",
                     "markdown", "preview"), "local user");
    QCOMPARE(convert("<https://example.invalid>", "markdown", "plain"), "https://example.invalid");
    QCOMPARE(convert("[local](file:///tmp/hidden) [user](https://user:pass@example.invalid)",
                     "markdown", "plain"), "local user");
    QCOMPARE(convert("**proof**", "markdown", "rich"), "<b>proof</b>");
    QCOMPARE(convert("<b>proof</b>", "rich", "markdown"), "**proof**");
    for (const auto rich : {"<b>Hello </b>world", "A<i>mid</i>word", "One <i> two </i>three",
                            "<b>First\nSecond</b>", "<b>  </b>plain"}) {
      const auto markdown = convert(rich, "rich", "markdown");
      QCOMPARE(convert(markdown, "markdown", "plain"), convert(rich, "rich", "plain").trimmed());
    }
    QCOMPARE(convert("<b>Hello </b>world", "rich", "markdown"), "**Hello** world");
    QCOMPARE(convert("A*mid*word", "markdown", "preview"), "A<i>mid</i>word");
    QVERIFY(!convert("<img src='file:///tmp/ignore'>", "rich", "preview").contains("<img"));
    app.call("compose", false);
    auto *body = app.item("draftBody");
    QTRY_VERIFY(body->isVisible());
    body->setProperty("text", "Hello");
    QMetaObject::invokeMethod(body, "selectAll");
    app.click("draftBold");
    QTRY_COMPARE(body->property("text").toString(), "<b>Hello</b>");
    auto capture = [&](int width, const QString &name) {
      if (const auto dir = qEnvironmentVariable("PLUNDER_FORMAT_CAPTURE"); !dir.isEmpty()) {
        QTest::qWait(150);
        const auto center = app.win->contentItem()->boundingRect().center().toPoint();
        QVERIFY(app.win->grabWindow().copy(QRect(center - QPoint(width / 2,340), QSize(width,680))).save(dir + "/" + name + ".png"));
      }
    };
    capture(800,"Compose");
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_I, Qt::ControlModifier);
    QCOMPARE(body->property("text").toString(), "<b><i>Hello</i></b>");
    QTest::keyClick(app.win, Qt::Key_I, Qt::ControlModifier);
    QCOMPARE(body->property("text").toString(), "<b>Hello</b>");
    app.click("draftBold");
    QCOMPARE(body->property("text").toString(), "Hello");
    QCOMPARE(body->property("selectedText").toString(), "Hello");
    app.click("draftBold");
    app.item("draftFormat")->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(body->property("text").toString(), "**Hello**");
    QMetaObject::invokeMethod(body, "selectAll");
    app.click("draftBold");
    QCOMPARE(body->property("text").toString(), "Hello");
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_B, Qt::ControlModifier);
    QCOMPARE(body->property("text").toString(), "**Hello**");
    body->setProperty("text", "Amidword");
    QVERIFY(QMetaObject::invokeMethod(body, "select", Q_ARG(int, 1), Q_ARG(int, 4)));
    body->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_I, Qt::ControlModifier);
    QCOMPARE(body->property("text").toString(), "A*mid*word");
    QTest::keyClick(app.win, Qt::Key_I, Qt::ControlModifier);
    QCOMPARE(body->property("text").toString(), "Amidword");
    body->setProperty("text", " Hello ");
    QMetaObject::invokeMethod(body, "selectAll");
    app.click("draftBold");
    QCOMPARE(body->property("text").toString(), " **Hello** ");
    QCOMPARE(body->property("selectedText").toString(), "Hello");
    app.click("draftBold");
    QCOMPARE(body->property("text").toString(), " Hello ");
    body->setProperty("text", "  ");
    QMetaObject::invokeMethod(body, "selectAll");
    app.click("draftBold");
    QCOMPARE(body->property("text").toString(), "  ");
    body->setProperty("text","First\nSecond");
    QMetaObject::invokeMethod(body,"selectAll");
    QTRY_COMPARE(body->property("selectedText").toString(),QString("First\nSecond"));
    app.click("draftList");
    QCOMPARE(body->property("text").toString(),QString("- First\n- Second"));
    app.click("draftList");
    QCOMPARE(body->property("text").toString(),QString("First\nSecond"));
    body->setProperty("text", "- First\nSecond\n  * Third\n+ Fourth");
    QMetaObject::invokeMethod(body, "selectAll");
    app.click("draftList");
    QCOMPARE(body->property("text").toString(), "- First\n- Second\n  * Third\n+ Fourth");
    app.click("draftList");
    QCOMPARE(body->property("text").toString(), "First\nSecond\n  Third\nFourth");
    body->setProperty("text", "First\n\n  Second");
    QMetaObject::invokeMethod(body, "selectAll");
    app.click("draftList");
    QCOMPARE(body->property("text").toString(), "- First\n\n  - Second");
    app.click("draftList");
    QCOMPARE(body->property("text").toString(), "First\n\n  Second");
    {
#ifdef Q_OS_MACOS
      if (QGuiApplication::platformName() == "cocoa") {
        DraftFormats native;
        QSignalSpy ready(&native, &DraftFormats::spellingReady);
        native.checkSpelling("👋 qzzzzxxxyyy", 3, -1);
        QTRY_VERIFY(!ready.isEmpty());
        QCOMPARE(ready.first().at(1).toInt(), 3);
      }
#endif
      body->setProperty("text", "👋 wrng");
      app.click("draftSpell");
      auto *editor = app.win->findChild<QObject *>("draftEditor");
      QCOMPARE(body->property("selectedText").toString(),QString("wrng"));
      auto *guess = visualChild(app.win->contentItem(),"suggestion-0");
      QVERIFY(guess);
      guess->forceActiveFocus();
      QTest::keyClick(app.win,Qt::Key_Space);
      QCOMPARE(body->property("text").toString(),QString("👋 wrong"));
      const int stale = editor->property("spellRequest").toInt();
      body->setProperty("text","Changed");
      emit app.formats.spellingReady(stale, 3, 4, {"wrong"});
      QVERIFY(!app.item("skipWord")->isVisible());
      QCOMPARE(body->property("text").toString(),QString("Changed"));
    }
    body->setProperty("text","**Hello**");
    auto *split = visualChild(app.win->contentItem(), "draftSplit");
    QVERIFY(split);
    QCOMPARE(split->height(), 34);
    QTest::mouseClick(app.win, Qt::LeftButton, {}, split->mapToScene(split->boundingRect().center()).toPoint());
    QTRY_VERIFY(app.item("draftPreview")->isVisible());
    capture(1100,"Compose-Markdown");
    auto *source = visualChild(app.win->contentItem(), "draftSource");
    QVERIFY(source && split->property("primary").toBool());
    source->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(app.win, Qt::Key_Space);
    QTRY_VERIFY(!app.item("draftPreview")->isVisible());
    QCOMPARE(body->property("text").toString(), "**Hello**");
    app.click("saveDraft");
    QTRY_COMPARE(app.current("body").toString(), "**Hello**");
    QTRY_VERIFY(app.win->property("navigating").toBool());
    app.call("compose", true);
    QTRY_COMPARE(app.item("draftFormat")->property("currentIndex").toInt(), 1);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\\n")));
  }

  void draftEditStaysInAccount() {
    Desktop app;
    QVERIFY(app.open());
    app.call("navigate", "drafts");
    QTRY_COMPARE(app.current("id").toInt(), 12);
    QTRY_VERIFY(app.current("body").isValid());
    const auto original = app.current("body");
    QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(app.current("id").toInt(), 12);
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    app.call("compose", true);
    auto *body = app.item("draftBody");
    QTRY_VERIFY(body->hasActiveFocus());
    body->setProperty("text", "Personal edit");
    app.click("saveDraft");
    QTRY_COMPARE(app.current("body").toString(), QString("Personal edit"));
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.ids().size(), 2);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(app.current("accountId").toString(), QString("work"));
    QTRY_COMPARE(app.current("body"), original);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void changingFromCreatesSeparateDraft() {
    Desktop app;
    QVERIFY(app.open());
    app.call("navigate", "drafts");
    QTRY_COMPARE(app.current("accountId").toString(), QString("work"));
    QTRY_VERIFY(app.current("body").isValid());
    const auto original = app.current("body");
    app.call("compose", true);
    auto *body = app.item("draftBody");
    QTRY_VERIFY(body->hasActiveFocus());
    auto *account = app.item("draftAccount");
    QVERIFY(account);
    account->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_Down);
    QTRY_COMPARE(account->property("currentText").toString(), QString("Personal"));
    body->setProperty("text", "New copy");
    app.click("saveDraft");
    QTRY_COMPARE(app.current("body").toString(), QString("New copy"));
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.ids(), QStringList({"13", "12", "12"}));
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(app.current("accountId").toString(), QString("work"));
    QTRY_COMPARE(app.current("body"), original);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join("\n")));
  }

  void draftSurvivesServiceRestart_data() {
    QTest::addColumn<bool>("reused");
    QTest::newRow("ID is gone") << false;
    QTest::newRow("ID belongs to another draft") << true;
  }
  void draftSurvivesServiceRestart() {
    QFETCH(bool, reused);
    Desktop app;
    QVERIFY(app.open());
    auto *body = app.item("draftBody");
    app.call("compose", false);
    QTRY_VERIFY(!app.win->property("navigating").toBool());
    body->setProperty("text", "first");
    app.click("saveDraft");
    QTRY_COMPARE(app.current("body").toString(), QString("first"));
    QCOMPARE(app.current("id").toInt(), 16);
    app.call("compose", true);
    QTRY_VERIFY(body->hasActiveFocus());
    body->setProperty("text", "second");

    QVERIFY(plunder({"shutdown"}));
    QTRY_VERIFY(app.win->property("disconnected").toBool());
    app.click("saveDraft"); // Reconnect starts a fresh service.
    QVERIFY(app.waitReady());
    if (reused) {
      // Another window saves a new draft, which takes the old ID.
      Desktop other;
      QVERIFY(other.open());
      other.call("compose", false);
      QTRY_VERIFY(!other.win->property("navigating").toBool());
      other.item("draftBody")->setProperty("text", "other");
      other.click("saveDraft");
      QTRY_COMPARE(other.current("body").toString(), QString("other"));
      QCOMPARE(other.current("id").toInt(), 16);
      QTRY_VERIFY(app.win->property("state")
                      .value<QJSValue>()
                      .property("messages")
                      .property(0)
                      .property("preview")
                      .toString() == "other");
    }
    app.click("saveDraft");
    QTRY_COMPARE(app.win->property("view").toString(), QString("drafts"));
    QTRY_COMPARE(app.current("body").toString(), QString("second"));
    const auto expected = reused ? QStringList({"17", "16", "12", "12"})
                                 : QStringList({"16", "12", "12"});
    QCOMPARE(app.ids(), expected);
    // This service was started by the window, not the fixture.
    QVERIFY(plunder({"shutdown"}));
    QTRY_VERIFY(app.win->property("disconnected").toBool());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void filtersKeepTheSelection() {
    Desktop app;
    QVERIFY(app.open());
    for (int i = 0; i < 4; ++i)
      QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(app.current("id").toInt(), 5);
    app.click("unreadFilter");
    QTRY_VERIFY(!app.ids().contains("6"));
    QCOMPARE(app.current("id").toInt(), 5);

    // The sheet counts what the filtered list will show.
    QTest::keyClick(app.win, Qt::Key_K, Qt::ControlModifier);
    QTRY_VERIFY(app.item("searchText")->hasActiveFocus());
    auto *sheet = app.win->findChild<QObject *>("searchSheet");
    QVERIFY(sheet);
    app.item("searchText")->setProperty("text", "Zoe");
    QCOMPARE(sheet->property("found").toInt(), 0);
    app.item("searchText")->setProperty("text", "Paris");
    QTRY_COMPARE(sheet->property("found").toInt(), 1);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_COMPARE(app.ids(), QStringList({"5"}));
    QTRY_VERIFY(app.win->property("navigating").toBool());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.ids().size() > 1);
    QCOMPARE(app.current("id").toInt(), 5);
    app.click("unreadFilter");
    QTRY_VERIFY(app.ids().contains("6"));
    QCOMPARE(app.current("id").toInt(), 5);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void offlineReader() {
    QTcpServer listener;
    QVERIFY(listener.listen(QHostAddress::LocalHost, 0));
    QSignalSpy connections(&listener, &QTcpServer::newConnection);
    service.reset();
    qputenv("PLUNDER_FAKE_HTTP_PORT", QByteArray::number(listener.serverPort()));
    const bool started = service.emplace().start();
    qunsetenv("PLUNDER_FAKE_HTTP_PORT");
    QVERIFY(started);
    Desktop app;
    app.theme.setChoice("tokyo-night");
    QElapsedTimer timer;
    timer.start();
    QVERIFY(app.open());
    app.win->resize(1100, 800);
    QTRY_VERIFY(app.win->property("loaded").toBool());
    QTRY_VERIFY(app.item("previewAttachment")->isVisible());
    QVERIFY(!app.win->grabWindow().isNull());
    const auto initial = timer.elapsed();
    app.click("previewAttachment");
    QTRY_VERIFY(app.popupVisible("attachmentPreview"));
    auto *image = app.item("attachmentImage");
    QVERIFY(image);
    QTRY_COMPARE(image->property("status").toInt(), 1); // Image.Ready
    QVERIFY(image->property("source").toUrl().scheme() == "data");
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(!app.popupVisible("attachmentPreview"));
    QTRY_VERIFY(image->property("source").toUrl().isEmpty());

    timer.restart();
    app.call("openRow", 4);
    auto *sheet = app.item("newsletterSheet");
    QVERIFY(sheet);
    QTRY_VERIFY(sheet->isVisible());
    QCOMPARE(app.current("accountId").toString(), QString("personal"));
    QCOMPARE(app.current("id").toInt(), 5);
    QCOMPARE(sheet->property("color").value<QColor>(), QColor(Qt::white));
    QCOMPARE(app.item("newsletterTitle")->property("text").toString(),
             QString("The winter issue is here"));
    QCOMPARE(app.item("replyPrompt")->property("text").toString(),
             QString("Reply to The Paris Review"));
    QCOMPARE(app.item("imageNotice")->property("text").toString(),
             QString("Remote images blocked"));
    QVERIFY(!app.item("plainBody")->isVisible());
    const auto capture = app.win->grabWindow();
    QVERIFY(!capture.isNull());
    const auto newsletter = timer.elapsed();
    const auto dir = qEnvironmentVariable("PLUNDER_READER_CAPTURE");
    if (!dir.isEmpty())
      QVERIFY(capture.save(QDir(dir).filePath("Html-Dark.png")));
    app.click("togglePlain");
    QTRY_VERIFY(!sheet->isVisible() && app.item("plainBody")->isVisible());
    QVERIFY(app.current("body").toString().contains("winter issue"));
    app.call("openRow", 0);
    QTRY_VERIFY(app.item("previewAttachment")->isVisible());
    app.call("openRow", 4);
    QTRY_VERIFY(sheet->isVisible());
    app.win->resize(640, 480);
    QTRY_COMPARE(sheet->width(), 592.0);
    QVERIFY(app.item("togglePlain")->isVisible());
    app.win->resize(1100, 800);

    // A draft with image-shaped text must stay literal on the plain path.
    const QString url = QString("http://127.0.0.1:%1/image").arg(listener.serverPort());
    const QString literal = QString("<img src=\"%1\">").arg(url);
    app.call("compose", false);
    QTRY_VERIFY(app.item("draftBody")->isVisible());
    app.item("draftBody")->setProperty("text", literal);
    app.click("saveDraft");
    QTRY_COMPARE(app.current("body").toString(), literal);
    QTRY_VERIFY(app.item("plainBody")->isVisible() && !sheet->isVisible());
    QVERIFY(!app.win->grabWindow().isNull());
    QTest::qWait(150);
    QCOMPARE(app.network.blocked.load(), 0);
    QCOMPARE(connections.count(), 0);
    qInfo() << "First reader frame (ms)" << initial << "newsletter frame (ms)"
            << newsletter << "mail requests" << connections.count();

    // Exercise the independent request guard, even when extraction is working.
    auto *reply = app.engine.networkAccessManager()->get(QNetworkRequest(QUrl(url)));
    QTRY_VERIFY(reply->isFinished());
    QCOMPARE(reply->error(), QNetworkReply::ContentAccessDenied);
    QCOMPARE(app.network.blocked.load(), 1);
    QCOMPARE(connections.count(), 0);
    reply->deleteLater();
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void selectionGestures() {
    Desktop app;
    QVERIFY(app.open());
    auto *list = app.item("conversations");
    auto row = [list](int i) { return visualChild(list, QString("conversation-%1").arg(i)); };
    QTRY_VERIFY(row(0) && row(1) && row(2) && row(3));
    auto point = [&](int i) { return row(i)->mapToScene(row(i)->boundingRect().center()).toPoint(); };
    auto selected = [&](int i) { return row(i)->property("selected").toBool(); };
    QTest::mouseClick(app.win, Qt::LeftButton, {}, point(1));
    QTRY_VERIFY(selected(1));
    QTest::mouseClick(app.win, Qt::LeftButton, Qt::ControlModifier, point(3));
    QVERIFY(selected(1) && !selected(2) && selected(3));
    QTest::mouseClick(app.win, Qt::LeftButton, {}, point(2));
    QVERIFY(!selected(1) && selected(2) && !selected(3));
    QTest::mouseClick(app.win, Qt::LeftButton, Qt::ShiftModifier, point(0));
    QVERIFY(selected(0) && selected(1) && selected(2));
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QVERIFY(!selected(0) && selected(1) && selected(2));
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QTest::keyClick(app.win, Qt::Key_Down, Qt::ShiftModifier);
    QVERIFY(!selected(1) && selected(2) && selected(3));
    const auto held = point(0);
    QTest::mousePress(app.win, Qt::LeftButton, {}, held);
    QTRY_VERIFY(selected(0));
    QTest::mouseRelease(app.win, Qt::LeftButton, {}, held);
    QVERIFY(selected(0) && selected(1) && selected(2) && !selected(3));
    QTest::mouseClick(app.win, Qt::LeftButton, {}, row(1)->mapToScene(QPointF(18, 20)).toPoint());
    QVERIFY(selected(0) && !selected(1) && selected(2));
    QVERIFY(list->hasActiveFocus());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void selectAllConversations() {
    Desktop app;
    QVERIFY(app.open());
    auto *list = app.item("conversations");
    auto *title = app.item("mailboxTitle");
    const auto original = app.ids();
    const auto count = original.size();
    QVERIFY(count > 1);
    app.item("messageScroll")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QCOMPARE(title->property("text").toString(), QString("%1 selected").arg(count));
    QVERIFY(list->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(app.win, Qt::Key_Space);
    QCOMPARE(title->property("text").toString(), QString("%1 selected").arg(count - 1));
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_COMPARE(app.ids(), original.mid(0, 1));
    QTRY_VERIFY(app.item("toastUndo")->isVisible());
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(app.ids(), original);

    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(app.win, Qt::Key_E);
    QTRY_VERIFY(app.ids().isEmpty());
    QTRY_VERIFY(app.item("toastUndo")->isVisible());
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QVERIFY(!app.item("sampleSelectPage")->isVisible());
    QTest::keyClick(app.win, Qt::Key_Z, Qt::ControlModifier);
    QTRY_COMPARE(app.ids(), original);
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QVERIFY(!app.item("sampleSelectPage")->isVisible());
    QVERIFY(list->hasActiveFocus());

    app.call("openSearch");
    auto *input = app.item("searchText");
    QTRY_VERIFY(input->hasActiveFocus());
    input->setProperty("text", "Studio");
    QTest::keyClick(app.win, Qt::Key_A, Qt::ControlModifier);
    QCOMPARE(input->property("selectedText").toString(), "Studio");
    QVERIFY(!app.item("sampleSelectPage")->isVisible());
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void sampleSelection() {
    Desktop other, app;
    QVERIFY(other.open());
    QVERIFY(app.open());
    auto *win = app.win;
    auto *list = app.item("conversations");
    auto *title = app.item("mailboxTitle");
    const auto original = app.ids();
    QTRY_COMPARE(other.ids(), original);
    win->setProperty("unified", true);
    win->setProperty("buttonClearance", 79);
    win->setProperty("senderPhotos", true);
    QTRY_VERIFY(visualChild(list, "rowAvatar"));
    if (const auto path = qEnvironmentVariable("PLUNDER_SAMPLE_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(100);
      QVERIFY(win->grabWindow().save(path + "/Initials.png"));
    }
    QTRY_VERIFY(app.item("sampleSelect")->isVisible());
    app.click("sampleSelect");
    QTRY_VERIFY(list->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_Space);
    QTest::keyClick(win, Qt::Key_Down, Qt::ShiftModifier);
    QTest::keyClick(win, Qt::Key_Down, Qt::ShiftModifier);
    QTRY_COMPARE(title->property("text").toString(), "3 selected");
    auto *first = visualChild(list, "conversation-0");
    auto *cursor = visualChild(list, "conversation-2");
    QVERIFY(first && cursor && first->property("selected").toBool());
    QVERIFY(!visualChild(list, "rowAvatar"));
    QVERIFY(visualChild(first, "rowCheck--1"));
    QVERIFY(!first->property("outlined").toBool() && cursor->property("outlined").toBool());
    auto *archive = visualChild(win->contentItem(), "sampleArchive");
    QVERIFY(archive && archive->isEnabled());
    if (const auto path = qEnvironmentVariable("PLUNDER_SAMPLE_CAPTURE"); !path.isEmpty()) {
      QTest::qWait(100);
      QVERIFY(win->grabWindow().save(path + "/Bulk-Select.png"));
    }
    archive->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(win, Qt::Key_Space);
    QTRY_COMPARE(app.ids(), original.mid(3));
    QTRY_COMPARE(other.ids(), original.mid(3));
    QTRY_VERIFY(app.item("toastUndo")->isVisible());
    app.click("toastUndo");
    QTRY_COMPARE(app.ids(), original);
    QTRY_COMPARE(other.ids(), original);
    // Undo restores the rows but keeps the observer on its surviving neighbor.
    other.call("openRow", 0);
    QTRY_COMPARE(other.current("id").toString(), original.first());
    QVERIFY(other.current("unread").toBool());
    app.call("openRow", 0);
    win->resize(800, 1000);
    QTRY_VERIFY(app.item("sampleCover")->isVisible());
    QTRY_COMPARE(app.item("sampleCover")->height(), 220);
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(list->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_A, Qt::ControlModifier);
    QTRY_COMPARE(title->property("text").toString(), QString("%1 selected").arg(original.size()));
    QVERIFY(visualChild(win->contentItem(), "sampleRead"));
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(app.item("sampleSelect")->isVisible());
    QVERIFY(list->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_Down, Qt::ShiftModifier);
    QTRY_COMPARE(title->property("text").toString(), "2 selected");
    auto *mark = visualChild(win->contentItem(), "sampleRead");
    QVERIFY(mark && mark->isEnabled());
    QTRY_VERIFY(mark->mapToScene({}).y() >= 56);
    QTest::mouseClick(win, Qt::LeftButton, {}, mark->mapToScene(mark->boundingRect().center()).toPoint());
    QTRY_VERIFY(!other.current("unread").toBool());
    QTRY_VERIFY(app.item("sampleSelect")->isEnabled());
    app.click("sampleSelect");
    QTest::keyClick(win, Qt::Key_Space);
    QTRY_COMPARE(title->property("text").toString(), "1 selected");
    // A change from a second client invalidates the selection revision.
    QVERIFY(plunder({"star", "work:1"}));
    QTRY_VERIFY(app.item("sampleSelect")->isVisible());
    QCOMPARE(app.ids(), original);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void unifiedSidebar() {
    Desktop app;
    QVERIFY(app.open());
    auto *win = app.win;
    auto *list = app.item("conversations");
    auto *toggle = app.item("dockToggle");
    auto *show = app.item("listToggle");
    QVERIFY(list && toggle && show);
    win->resize(1440, 768);
    QVERIFY(!win->property("unified").toBool());
    QVERIFY(!toggle->isVisible() && visualChild(win->contentItem(), "composeButton"));
    app.call("toggleSidebar");
    QVERIFY(win->property("wide").toBool());

    // Supply the native measurements without requiring the Cocoa plugin.
    win->setProperty("buttonClearance", 79);
    win->setProperty("headerShift", 4);
    win->setProperty("unified", true);
    QTRY_VERIFY(toggle->isVisible() && !show->isVisible());
    QTRY_COMPARE(toggle->mapToScene(toggle->boundingRect().center()).y(), 26);
    QCOMPARE(toggle->property("text").toString(), "Hide Sidebar");
    QTRY_VERIFY(visualChild(win->contentItem(), "nav-inbox"));
    QCOMPARE(visualChild(win->contentItem(), "nav-inbox")->height(), 32);
    QTRY_COMPARE(app.item("mailboxTitle")->mapToScene({}).x(), 248);
    const auto id = app.current("id");
    list->setProperty("contentY", 120);
    const auto scroll = list->property("contentY");
    toggle->forceActiveFocus(Qt::TabFocusReason);
    QTest::keyClick(win, Qt::Key_Space);
    QTRY_VERIFY(list->hasActiveFocus());
    QTRY_COMPARE(list->mapToScene({}).x(), 4);
    QCOMPARE(list->property("contentY"), scroll);
    QCOMPARE(app.current("id"), id);
    QVERIFY(show->isVisible() && !toggle->isVisible());
    QVERIFY(show->mapToScene({}).x() >= 79);
    QCOMPARE(show->property("text").toString(), "Show Sidebar");
    QVERIFY(app.item("listCompose")->isVisible());

    win->resize(1119, 768);
    QTRY_VERIFY(!win->property("canDock").toBool());
    app.click("listToggle");
    QTRY_VERIFY(win->activeFocusItem() && win->activeFocusItem()->objectName() == "nav-inbox");
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(win->property("navigating").toBool());
    win->resize(1120, 768);
    QTRY_VERIFY(win->property("canDock").toBool());
    QVERIFY(!win->property("wide").toBool());
    app.click("listToggle");
    QTRY_COMPARE(list->mapToScene({}).x(), 236);
    win->setProperty("collapseSidebar", false);
    win->resize(959, 768);
    QTRY_VERIFY(!win->property("wide").toBool());
    win->resize(960, 768);
    QTRY_COMPARE(list->width(), 280);
    QTRY_COMPARE(visualChild(win->contentItem(), "nav-inbox")->height(), 32);
    QVERIFY(win->property("wide").toBool());
    win->resize(900, 768);
    QTRY_VERIFY(!win->property("narrow").toBool() && show->isVisible());
    win->resize(899, 768);
    QTRY_VERIFY(app.item("readerToggle")->isVisible());
    win->resize(640, 480);
    QTRY_VERIFY(app.item("readerToggle")->mapToScene({}).x() >= 79);
    auto *search = app.item("readerSearch");
    QTRY_COMPARE(search->mapToScene({search->width(), 0}).x(), 624);
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(show->isVisible());
    QTest::keyClick(win, Qt::Key_T, Qt::ControlModifier);
    QTRY_COMPARE(win->property("tabSpace").toInt(), 40);
    QTRY_VERIFY(list->mapToScene({}).y() >= 96);
    win->resize(1440, 768);
    app.call("setQuery", "Winter");
    QTRY_VERIFY(app.item("dockToggle")->isVisible());
    app.call("toggleSidebar");
    QCOMPARE(win->property("query").toString(), "Winter");
    // A reply needs the selected header from the asynchronous search.
    QTRY_VERIFY(!win->property("selectedContent").toString().isEmpty());
    QTRY_VERIFY(show->isVisible());
    QTRY_VERIFY(app.current("subject").toString().contains("Winter"));
    app.call("compose", true);
    QTRY_VERIFY(app.item("draftBody")->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_J);
    QVERIFY(!show->isEnabled());
    win->close();
    QTRY_VERIFY(app.popupVisible("confirmDiscard"));
    QTest::keyClick(win, Qt::Key_Space);
    QTRY_VERIFY(!app.popupVisible("confirmDiscard"));
    QCOMPARE(app.item("draftBody")->property("text").toString(), "j");
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void keyboardRoundTrip_data() {
    QTest::addColumn<QSize>("size");
    for (auto size : {QSize(1440, 1024), QSize(1120, 800), QSize(1119, 800),
                      QSize(1024, 768), QSize(900, 800), QSize(899, 800),
                      QSize(800, 1000), QSize(640, 480)})
      QTest::addRow("%dx%d", size.width(), size.height()) << size;
  }

  void keyboardRoundTrip() {
    QFETCH(QSize, size);
    Desktop app;
    QVERIFY(app.open());
    auto *win = app.win;
    auto *list = app.item("conversations");
    auto *reader = app.item("messageScroll");
    QVERIFY(list && reader);
    win->resize(size);
    const bool tiled = size.width() < 900;
    const bool sidebar = size.width() >= 1120;
    QTRY_COMPARE(win->property("wide").toBool(), sidebar);
    QTRY_COMPARE(win->property("narrow").toBool(), tiled);
    if (tiled) {
      QTRY_VERIFY(reader->hasActiveFocus());
      QTest::keyClick(win, Qt::Key_Escape);
    }
    QTRY_VERIFY(list->isVisible() && list->hasActiveFocus());
    QTRY_COMPARE(reader->isVisible(), !tiled);
    // ListView has four pixels of inset on both sides. The split includes
    // the one-pixel divider in the 360-pixel list allocation.
    QTRY_COMPARE(list->width(), tiled ? size.width() - 8 : 351);
    QTRY_COMPARE(list->mapToScene({0, 0}).x(), sidebar ? 236 : 4);
    QTest::keyClick(win, Qt::Key_Tab);
    QVERIFY(win->activeFocusItem() && win->activeFocusItem()->isVisible());
    QVERIFY(!list->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_Tab, Qt::ShiftModifier);
    QVERIFY(list->hasActiveFocus());
    QTest::keyClick(win, Qt::Key_J);
    QTest::keyClick(win, Qt::Key_K);
    QTRY_COMPARE(win->property("position").toInt(), 0);
    const int last = list->property("count").toInt() - 1;
    QVERIFY(last > 1);
    for (int i = 0; i < last; ++i)
      QTest::keyClick(win, Qt::Key_Down);
    QTRY_COMPARE(win->property("position").toInt(), last);
    auto offset = [&] {
      return list->property("contentY").toDouble() -
             list->property("originY").toDouble();
    };
    QTRY_VERIFY(offset() > 0);
    const auto before = offset();
    const auto key = win->property("selectedKey").toString();
    QVERIFY(!key.isEmpty());
    auto capture = [&](const QString &name) {
      const auto path = qEnvironmentVariable("PLUNDER_NAVIGATION_CAPTURE");
      if (path.isEmpty() || size != QSize(800, 1000))
        return;
      QTest::qWait(100);
      QVERIFY(win->grabWindow().save(QDir(path).filePath(name + ".png")));
    };
    capture("01-list");
    QTest::keyClick(win, Qt::Key_Return);
    QTRY_VERIFY(reader->isVisible() && win->property("loaded").toBool());
    QTRY_COMPARE(list->isVisible(), !tiled);
    QTRY_VERIFY(tiled ? reader->hasActiveFocus() : list->hasActiveFocus());
    if (tiled) {
      QTest::keyClick(win, Qt::Key_Tab);
      QVERIFY(win->activeFocusItem() && win->activeFocusItem()->isVisible());
      QVERIFY(!reader->hasActiveFocus());
      QTest::keyClick(win, Qt::Key_Tab, Qt::ShiftModifier);
      QVERIFY(reader->hasActiveFocus());
    }
    QCOMPARE(win->property("selectedKey").toString(), key);
    capture("02-reader");
    QTest::keyClick(win, Qt::Key_Escape);
    QTRY_VERIFY(list->isVisible() && list->hasActiveFocus());
    QTRY_COMPARE(reader->isVisible(), !tiled);
    QCOMPARE(win->property("selectedKey").toString(), key);
    QTRY_COMPARE(offset(), before);
    capture("03-back");
    QTest::keyClick(win, Qt::Key_Up);
    QTRY_COMPARE(win->property("position").toInt(), last - 1);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void readerScrollsFromTheKeyboard() {
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(640, 480);
    QTRY_VERIFY(app.win->property("narrow").toBool());
    auto *scroll = app.item("messageScroll");
    QVERIFY(scroll);
    QTRY_VERIFY(scroll->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.item("conversations")->hasActiveFocus());
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(scroll->hasActiveFocus());
    auto y = [&] { return scroll->property("contentY").toDouble(); };
    auto end = [&] {
      return scroll->property("contentHeight").toDouble() - scroll->height();
    };
    QTRY_VERIFY(end() > 40);
    QCOMPARE(y(), 0.0);
    QTest::keyClick(app.win, Qt::Key_Down);
    QCOMPARE(y(), 40.0);
    QTest::keyClick(app.win, Qt::Key_Up);
    QCOMPARE(y(), 0.0);
    for (auto [down, up] : {std::pair{Qt::Key_PageDown, Qt::Key_PageUp},
                            std::pair{Qt::Key_End, Qt::Key_Home}}) {
      QTest::keyClick(app.win, down);
      QVERIFY(y() > 40);
      QTest::keyClick(app.win, up);
      QCOMPARE(y(), 0.0);
    }
    QTest::keyClick(app.win, Qt::Key_Space);
    QVERIFY(y() > 40);
    QTest::keyClick(app.win, Qt::Key_End);
    QCOMPARE(y(), end());
    // The next message starts at its top.
    QTest::keyClick(app.win, Qt::Key_J);
    QCOMPARE(y(), 0.0);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void rightToLeftMirrorsPopups() {
    const QLocale previous;
    QLocale::setDefault(QLocale("ar"));
    const auto restore = qScopeGuard([&] { QLocale::setDefault(previous); });
    Desktop app;
    QVERIFY(app.open());
    app.win->resize(1000, 700);
    QTRY_VERIFY(!app.win->property("wide").toBool());
    auto left = [&](QQuickItem *item) { return item->mapToScene({0, 0}).x(); };
    // The list leads from the right, and the toast trails on the left.
    QTRY_VERIFY(left(app.item("conversations")) > 500);
    app.win->setProperty("senderPhotos", true);
    auto *list = app.item("conversations");
    QTRY_VERIFY(visualChild(list, "rowAvatar"));
    const auto x = left(visualChild(list, "rowAvatar"));
    QCOMPARE(x, left(list) + list->width() - 64);
    app.click("sampleSelect");
    QTRY_VERIFY(visualChild(list, "rowCheck--1"));
    QCOMPARE(left(visualChild(list, "rowCheck--1")), x + 11);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(visualChild(list, "rowAvatar"));
    QTest::keyClick(app.win, Qt::Key_E);
    auto *toast = app.item("moveToast");
    QTRY_VERIFY(toast->isVisible());
    QTRY_COMPARE(left(toast), 24.0);

    auto mirrored = [](QQuickItem *item) {
      return item->property("mirrored").toBool();
    };
    QTest::keyClick(app.win, Qt::Key_F10);
    QTRY_VERIFY(app.popupVisible("applicationMenu"));
    QTRY_VERIFY(left(app.item("appCompose")) > 650);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    app.call("openDrawer");
    QTRY_VERIFY(app.win->activeFocusItem() &&
                app.win->activeFocusItem()->objectName() == "nav-inbox");
    QVERIFY(mirrored(app.win->activeFocusItem()));
    QTRY_VERIFY(left(app.win->activeFocusItem()) > 700);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());

    app.call("compose", false);
    QTRY_VERIFY(!app.win->property("navigating").toBool());
    QVERIFY(mirrored(app.item("saveDraft")));
    QTRY_VERIFY(left(app.item("saveDraft")) < 300);
    QTest::keyClick(app.win, Qt::Key_Escape);
    QTRY_VERIFY(app.win->property("navigating").toBool());
    app.call("preferences");
    QTRY_VERIFY(app.item("accountName")->isVisible());
    QTRY_VERIFY(left(app.item("accountColor")) < left(app.item("accountName")));
    QVERIFY(mirrored(app.item("accountColor")));
    app.item("preferencesSearch")->forceActiveFocus();
    QTest::keyClick(app.win, Qt::Key_P);
    QTest::keyClick(app.win, Qt::Key_Return);
    QTRY_VERIFY(app.item("themeChooser")->isVisible());
    QVERIFY(mirrored(app.item("themeChooser")));
    QTest::keyClick(app.win, Qt::Key_Tab, Qt::ControlModifier);
    QTRY_VERIFY(app.item("shortcutPreset")->isVisible());
    QVERIFY(mirrored(app.item("shortcutPreset")));
    QVERIFY(left(app.item("binding-message.star")) < 480);
    QVERIFY2(app.errors.isEmpty(), qPrintable(app.errors.join('\n')));
  }

  void teardownWithUpdatesPending() {
    QTemporaryDir dir;
    Theme theme(dir.path());
    for (int i = 0; i < 3; ++i) {
      QQmlApplicationEngine engine;
      engine.rootContext()->setContextProperty("theme", &theme);
      engine.load(QUrl("qrc:/qt/qml/Plunder/Ui/Main.qml"));
      QCOMPARE(engine.rootObjects().size(), 1);
      auto *window = engine.rootObjects().first();
      QTRY_VERIFY(window->property("ready").toBool());
      // The service outlives each window. An earlier archive can already
      // be visible when the next window subscribes.
      auto selected = [window] { return window->property("selectedKey").toString(); };
      auto revision = [window] {
        return window->property("committed").value<QJSValue>().property("revision").toInt();
      };
      const int initialRevision = revision();
      const auto before = selected();
      QVERIFY(!before.isEmpty());
      auto *archive = window->findChild<QQuickItem *>("archive");
      QVERIFY(archive);
      QVERIFY(QMetaObject::invokeMethod(archive, "click", Qt::DirectConnection));
      // Selection advances immediately, while the service reply still
      // needs the event loop. Destroy the window with this edit pending.
      QVERIFY(selected() != before);
      QCOMPARE(window->property("pendingCount").toInt(), 1);
      QCOMPARE(revision(), initialRevision);
    }
    QCoreApplication::processEvents();
  }

  void watchTheme() {
    QTemporaryDir dir;
    QVERIFY(QDir(dir.path()).mkdir("theme"));
    Theme theme(dir.path());
    theme.setChoice("system");
    QFile file(dir.filePath("theme/colors.toml"));
    QVERIFY(file.open(QIODevice::WriteOnly));
    file.write("background=\"#010203\"\n"
               "dark_background=\"#000000\"\n"
               "lighter_background=\"#111111\"\n"
               "selection=\"#222222\"\n"
               "bright_foreground=\"#ffffff\"\n"
               "dark_foreground=\"#333333\"\n"
               "accent=\"#112233\"\n"
               "green=\"#00ff00\"\n"
               "red=\"#ff0000\"\n"
               "yellow=\"#ffff00\"\n");
    file.close();
    QTRY_COMPARE(theme.colors()["surface-window"].toString(),
                 QString("#010203"));
    QVERIFY(theme.colors()["text-muted"] != "#333333");
    theme.setChoice("os");
    QVERIFY(theme.colors() != theme.omarchy());
    theme.setChoice("omarchy");
    QCOMPARE(theme.colors(), theme.omarchy());
    // Named hues are repaired against every live surface, too.
    QVERIFY(file.open(QIODevice::WriteOnly | QIODevice::Truncate));
    file.write("background=\"#7aa2f7\"\n"
               "dark_background=\"#7aa2f7\"\n"
               "lighter_background=\"#7aa2f7\"\n"
               "selection=\"#7aa2f7\"\n"
               "bright_foreground=\"#000000\"\n"
               "dark_foreground=\"#000000\"\n"
               "accent=\"#000000\"\n"
               "green=\"#000000\"\n"
               "red=\"#000000\"\n"
               "yellow=\"#000000\"\n");
    file.close();
    QTRY_COMPARE(theme.colors()["surface-window"].toString(),
                 QString("#7aa2f7"));
    QVERIFY(theme.colors()["hue-blue"] != "#7aa2f7");
    QVERIFY(theme.colors()["hue-blue"] != "#0a5fe0");
    theme.setChoice("light");
    QCOMPARE(theme.colors()["scrim"].toString(), QString("#5916181d"));
    QVERIFY(theme.colors()["surface-window"] != "#010203");
  }
};
int main(int argc, char *argv[]) {
  initializeMailRenderer();
  QApplication app(argc, argv);
  DesktopTest test;
  return QTest::qExec(&test, argc, argv);
}
#include "ui.moc"
