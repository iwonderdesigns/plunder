#pragma once
#include <QFileSystemWatcher>
#include <QIcon>
#include <QTimer>
#include <QVariantMap>

class Theme : public QObject {
  Q_OBJECT
  Q_PROPERTY(QVariantMap colors READ colors NOTIFY changed)
  Q_PROPERTY(QVariantMap assets READ assets CONSTANT)
  Q_PROPERTY(QVariantMap omarchy READ omarchy NOTIFY changed)
  Q_PROPERTY(QString systemPalette READ systemPalette NOTIFY changed)
  Q_PROPERTY(QString choice READ choice WRITE setChoice NOTIFY changed)
public:
  explicit Theme(QString directory = {});
  QVariantMap colors() const { return palette; }
  QVariantMap assets() const { return data; }
  QVariantMap omarchy() const { return live; }
  QString systemPalette() const;
  QIcon notificationIcon() const;
  QString choice() const { return selected; }
  void setChoice(QString name);
signals:
  void changed();

private:
  void reload();
  QString root, selected;
  QVariantMap palette, data, live;
  QFileSystemWatcher watcher;
  QTimer debounce;
};
