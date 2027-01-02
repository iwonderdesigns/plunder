#pragma once
#include <QJsonObject>
#include <QObject>
#include <QVariantMap>

// Non-secret desktop preferences. Account data stays in the encrypted store.
class ProfileSettings final : public QObject {
  Q_OBJECT
  Q_PROPERTY(QVariantMap initial READ initial CONSTANT)
public:
  explicit ProfileSettings(QString profile);
  QVariantMap initial() const { return snapshot; }
  Q_INVOKABLE bool save(const QString &group, const QVariantMap &changes);

  static QJsonObject read(const QString &profile);
  static bool update(const QString &profile, const QString &group, const QJsonObject &changes);

private:
  const QString directory;
  const QVariantMap snapshot;
};
