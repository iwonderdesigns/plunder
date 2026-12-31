#pragma once
#include "theme.h"
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlContext>
#include <QQuickView>

// Capture host-drawn, inert surfaces before starting any mailbox or tray.
inline int capturePlugin(const QString &destination) {
  QFile input;
  if (!input.open(stdin, QIODevice::ReadOnly))
    return 1;
  const auto report = QJsonDocument::fromJson(input.readAll()).object();
  QDir output(destination);
  if (report.isEmpty() || !output.mkpath("."))
    return 1;
  Theme theme;
  theme.setChoice("tokyo-night");
  QJsonArray files;
  auto capture = [&](QString kind, int index, QSize size) {
    for (bool tiled : {false, true}) {
      QQuickView view;
      view.rootContext()->setContextProperty("theme", &theme);
      view.setInitialProperties({{"report", report.toVariantMap()}, {"kind", kind}, {"slotIndex", index}});
      view.setResizeMode(QQuickView::SizeRootObjectToView);
      view.resize(tiled ? QSize(800, 1000) : size);
      view.setSource(QUrl("qrc:/qt/qml/Plunder/Ui/PluginCapture.qml"));
      if (view.status() != QQuickView::Ready)
        return false;
      view.show();
      QCoreApplication::processEvents();
      const auto path = output.filePath(QString("%1-%2-%3.png").arg(kind).arg(index + 1)
                                           .arg(tiled ? "tiled" : "desktop"));
      if (!view.grabWindow().save(path))
        return false;
      files.append(path);
    }
    return true;
  };
  if (!capture("access", 0, {800, 720}))
    return 1;
  if (!report["preferences"].toArray().isEmpty() && !capture("preferences", 0, {1100, 800}))
    return 1;
  for (int i = 0; i < report["views"].toArray().size(); ++i)
    if (!capture("view", i, {1440, 1024}))
      return 1;
  for (int i = 0; i < report["actions"].toArray().size(); ++i)
    if (!capture("action", i, {1440, 1024}))
      return 1;
  std::puts(QJsonDocument(files).toJson(QJsonDocument::Compact).constData());
  return 0;
}
