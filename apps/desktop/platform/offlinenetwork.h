#pragma once
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QQmlNetworkAccessManagerFactory>
#include <QTimer>
#include <atomic>

// Mail has no network privileges. Qt may create managers on loader threads.
// Keep the count for tests without retaining any sender-controlled URL.
class OfflineNetwork final : public QQmlNetworkAccessManagerFactory {
  class Denied final : public QNetworkReply {
  public:
    explicit Denied(QObject *parent) : QNetworkReply(parent) {
      setError(ContentAccessDenied, QStringLiteral("External resource blocked"));
      open(ReadOnly);
      QTimer::singleShot(0, this, [this] {
        setFinished(true);
        emit errorOccurred(error());
        emit finished();
      });
    }
    void abort() override {}
    qint64 readData(char *, qint64) override { return -1; }
  };

  class Manager final : public QNetworkAccessManager {
    OfflineNetwork &policy;

  public:
    Manager(QObject *parent, OfflineNetwork &policy)
        : QNetworkAccessManager(parent), policy(policy) {}

    QNetworkReply *createRequest(Operation op, const QNetworkRequest &request,
                                 QIODevice *data) override {
      const auto scheme = request.url().scheme();
      if (op == GetOperation && (scheme == "qrc" || scheme == "data"))
        return QNetworkAccessManager::createRequest(op, request, data);
      ++policy.blocked;
      return new Denied(this);
    }
  };

public:
  std::atomic<int> blocked{0};
  QNetworkAccessManager *create(QObject *parent) override {
    return new Manager(parent, *this);
  }
};
