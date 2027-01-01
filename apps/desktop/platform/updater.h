#pragma once
#include <QObject>
#include <QPointer>

// Only constructed by the packaged Cocoa application.
class Updater final : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool automatic READ automatic WRITE setAutomatic NOTIFY changed)
  Q_PROPERTY(bool downloads READ downloads WRITE setDownloads NOTIFY changed)
  Q_PROPERTY(bool ready READ ready NOTIFY changed)
public:
  explicit Updater(QObject *window);
  ~Updater() override;
  bool loaded() const;
  bool automatic() const;
  bool downloads() const;
  bool ready() const;
  void setAutomatic(bool value);
  void setDownloads(bool value);
  Q_INVOKABLE void check();
signals:
  void changed();
private:
  struct State;
  State *state;
};
