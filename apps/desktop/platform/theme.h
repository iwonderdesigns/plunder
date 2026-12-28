#pragma once
#include <QFileSystemWatcher>
#include <QTimer>
#include <QVariantMap>

class Theme : public QObject {
  Q_OBJECT
  Q_PROPERTY(QVariantMap colors READ colors NOTIFY changed)
  Q_PROPERTY(QVariantMap assets READ assets CONSTANT)
  Q_PROPERTY(QString choice READ choice WRITE setChoice NOTIFY changed)
public:
  explicit Theme(QString directory = {});
  QVariantMap colors() const { return palette; }
  QVariantMap assets() const { return data; }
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
