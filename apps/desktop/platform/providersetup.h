#pragma once

#include <QCache>
#include <QDeadlineTimer>
#include <QPointF>
#include <QProcess>
#include <QTimer>
#include <QVariantList>

// Only the bundled service handles provider connections and keyring access.
class ProviderSetup final : public QObject {
  Q_OBJECT
  Q_PROPERTY(QVariantMap favicons READ favicons NOTIFY faviconsChanged)
  Q_PROPERTY(bool imageSupport READ imageSupport CONSTANT)
  Q_PROPERTY(bool blockImages READ blockImages NOTIFY imagePolicyChanged)
  Q_PROPERTY(bool blockPixels READ blockPixels NOTIFY imagePolicyChanged)
  Q_PROPERTY(bool imagePolicyError READ imagePolicyError NOTIFY imagePolicyChanged)
  Q_PROPERTY(QVariantMap alerts READ alerts NOTIFY alertsChanged)
  Q_PROPERTY(bool alertError READ alertError NOTIFY alertsChanged)
  Q_PROPERTY(bool awaitingAccounts READ awaitingAccounts NOTIFY changed)
  Q_PROPERTY(bool syncing READ syncing NOTIFY changed)
  Q_PROPERTY(bool writerBusy READ writerBusy NOTIFY changed)
  Q_PROPERTY(bool editBusy READ editBusy NOTIFY changed)
  Q_PROPERTY(bool foregroundBusy READ foregroundBusy NOTIFY changed)
  Q_PROPERTY(QVariantMap syncDetail READ syncDetail NOTIFY syncProgress)
  Q_PROPERTY(int checkedHeaders READ checkedHeaders NOTIFY syncProgress)
  Q_PROPERTY(bool busy READ busy NOTIFY changed)
  Q_PROPERTY(QStringList staleAccounts READ staleAccounts NOTIFY changed)
  Q_PROPERTY(QVariantList accounts READ accounts NOTIFY changed)
  Q_PROPERTY(QString error READ error NOTIFY changed)

public:
  QVariantMap favicons() const { return visibleIcons; }
  Q_INVOKABLE void setFaviconDomains(const QVariantMap &domains);
  bool imageSupport() const;
  bool blockImages() const { return blockRemote; }
  bool blockPixels() const { return protectPixels; }
  bool imagePolicyError() const { return imageSaveFailed; }
  Q_INVOKABLE void setImagePolicy(bool block, bool protect);
  Q_INVOKABLE bool requestImages(const QString &account, const QString &id, const QString &generation, bool once);
  Q_INVOKABLE bool scrollHtml(QObject *page, QPointF position, int pixels);
  Q_INVOKABLE QObject *htmlProfile() const;
  Q_INVOKABLE void releaseHtml(const QString &url);
  enum class ReaderMode { Persistent, OneShot };
  explicit ProviderSetup(QString profile, QString executable = {}, ReaderMode mode = ReaderMode::Persistent);
  ~ProviderSetup() override;
  QVariantMap alerts() const { return options; }
  bool alertError() const { return failedSave; }
  Q_INVOKABLE void setAlerts(bool enabled, bool quiet, bool details);
  bool awaitingAccounts() const { return unresolved; }
  bool syncing() const { return syncPending || serviceSync; }
  QVariantMap syncDetail() const { return detail; }
  int checkedHeaders() const { return processed; }
  bool foregroundBusy() const { return pending; }
  bool writerBusy() const {
    const auto op = request.value(0);
    return writing || marking || (pending && op != "read" && op != "headers" &&
        op != "preview-smart" && op != "preview-part" && op != "save-part");
  }
  bool editBusy() const { return pending || writing || marking; }
  bool busy() const { return editBusy() || syncing(); }
  QStringList staleAccounts() const { return stale; }
  QVariantList accounts() const { return rows; }
  QString error() const { return failure; }
  Q_INVOKABLE void refresh();
  Q_INVOKABLE void poll(const QVariantMap &view = {}, bool mailOnly = false);
  Q_INVOKABLE bool discoverArchive(const QString &account, const QString &generation);
  Q_INVOKABLE bool sync(const QString &account, const QVariantMap &view);
  Q_INVOKABLE void add(const QString &alias, const QVariantMap &settings);
  Q_INVOKABLE void cancel();
  Q_INVOKABLE void closeReader();
  Q_INVOKABLE void stopSync();
  Q_INVOKABLE void serviceProgress(bool running, int headers, bool failed, bool refreshCounts, const QVariantMap &progress = {});
  Q_INVOKABLE void manage(const QString &account, const QVariantMap &settings);
  Q_INVOKABLE QString draftId() const;
  Q_INVOKABLE bool draft(const QString &account, const QVariantMap &input);
  Q_INVOKABLE bool markViewed(const QString &account, const QString &generation, const QString &id);
  Q_INVOKABLE bool edit(const QString &account, const QVariantMap &change);
  Q_INVOKABLE QString pickAttachment();
  Q_INVOKABLE QString exportPath(const QString &name);
  Q_INVOKABLE bool transferPart(const QString &account, const QVariantMap &options, bool approved);
  Q_INVOKABLE bool previewPart(const QString &account, const QVariantMap &options);
  Q_INVOKABLE bool savePart(const QString &account, const QVariantMap &options);
  Q_INVOKABLE bool browse(const QString &account, const QVariantMap &filters);
  Q_INVOKABLE bool mail(const QString &operation, const QString &account, const QString &argument, const QString &generation);

signals:
  void viewSaved(const QString &error);
  void faviconsChanged();
  void imagePolicyChanged();
  void alertsChanged();
  void changed();
  void added();
  void accountsLoaded();
  void progress(int headers);
  void editsUpdated(int count);
  void syncProgress();
  void syncPage(const QVariantMap &page);
  void syncStopped(bool failed);
  void mailReady(const QString &operation, const QString &account,
                 const QString &argument, const QVariantMap &result, const QString &error);

private:
  struct IconEntry {
    QString source;
    QDeadlineTimer expiry;
  };
  QCache<QString, IconEntry> iconCache{256};
  QProcess *iconWorker = nullptr;
  QVariantMap iconDomains, visibleIcons;
  void updateFavicons();
  void fetchFavicons(const QVariantMap &batch);
  bool blockRemote = true, protectPixels = true, imageSaveFailed = false;
  class MailRenderer *renderer = nullptr;
  void start(const QStringList &args, QByteArray payload = {});
  void finish(bool success, QByteArray out, QByteArray err);
  void receiveProgress(QByteArray data);
  void readFrame(const QJsonObject &frame);
  void readerExited(QProcess *worker);
  ReaderMode readerMode;
  QProcess *reader = nullptr;
  QTimer readerIdle;
  bool reading = false;
  QByteArray reply;
  void startSync(const QStringList &args, const QVariantMap &view);
  void finishSync(bool success);
  void syncReport(const QJsonObject &row);
  // Keep edit receipts independent of cancellation and reader framing.
  QProcess *editProcess = nullptr;
  QTimer editIdle, viewDrain;
  QMap<QString, QString> pendingViews;
  void drainViews();
  void sendWriterFrame(const QString &method, const QString &account, const QVariantMap &input, int count);
  QByteArray editReply;
  void closeWriter();
  void retireReader();
  void startWriter();
  bool writing = false;
  QString editMethod, editAccount, editGeneration;
  int editCount = 0;
  QVariantList editIndexes;
  QByteArray editDiagnostics;
  void editProgress();
  void finishEdits(bool success);
  QProcess viewProcess;
  bool marking = false;
  QString viewAccount, viewGeneration;
  void finishView(bool success);
  void viewResult(bool success, const QJsonObject &result, const QByteArray &err);
  QProcess syncProcess;
  bool syncPending = false;
  bool serviceSync = false;
  bool syncCanceled = false;
  bool refreshAfterSync = false;
  QString directory, program, failure, adding;
  QStringList request, stale;
  QByteArray diagnostics;
  QVariantMap detail;
  int processed = 0;
  QVariantList rows;
  QProcess process;
  QVariantMap options{{"enabled", true}, {"quiet", false}, {"details", true}};
  bool unresolved = false;
  bool failedSave = false;
  bool pending = false;
  bool canceled = false;
};
