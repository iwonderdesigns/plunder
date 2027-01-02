#include "mailrenderer.h"
#include "providersetup.h"
#include <QCoreApplication>
#include <QFileInfo>
#include <QFileDialog>
#include "profilesettings.h"
#include <QDateTime>
#include <QUuid>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>

ProviderSetup::ProviderSetup(QString profile, QString executable, ReaderMode mode)
    : readerMode(mode), directory(std::move(profile)), program(std::move(executable)) {
  const auto settings = ProfileSettings::read(directory);
  const auto reading = settings.value("reading").toObject();
  blockRemote = reading["blockImages"].toBool(true);
  protectPixels = reading["blockPixels"].toBool(true);
  if (settings.contains("notifications")) {
    const auto data = settings.value("notifications").toObject();
    failedSave = !data["enabled"].isBool() || !data["quiet"].isBool();
    options["enabled"] = !failedSave && data["enabled"].toBool();
    options["quiet"] = data["quiet"].toBool();
    options["details"] = !data.contains("details") || data["details"].toBool();
  }
  if (program.isEmpty())
    program = QCoreApplication::applicationDirPath() + "/plunderd";
  auto env = QProcessEnvironment::systemEnvironment();
  env.insert("PLUNDER_RUNTIME_DIR", directory);
  readerIdle.setSingleShot(true);
  readerIdle.setInterval(60000);
  connect(&readerIdle, &QTimer::timeout, this, &ProviderSetup::retireReader);
  process.setProcessEnvironment(env);
  auto syncEnv = env;
  syncEnv.insert("PLUNDER_DESKTOP_PROGRESS", "1");
  syncProcess.setProcessEnvironment(syncEnv);
  viewDrain.setSingleShot(true);
  viewDrain.setInterval(500);
  connect(&viewDrain, &QTimer::timeout, this, &ProviderSetup::drainViews);
  editIdle.setSingleShot(true);
  editIdle.setInterval(60000);
  connect(&editIdle, &QTimer::timeout, this, &ProviderSetup::closeWriter);
  viewProcess.setProcessEnvironment(env);
  connect(&viewProcess, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
    finishView(status == QProcess::NormalExit && code == 0);
  });
  connect(&viewProcess, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finishView(false);
  });
  connect(&syncProcess, &QProcess::readyReadStandardOutput, this, [this] {
    if (!syncing()) return;
    // QProcess may split a line or deliver multiple committed pages together.
    while (syncProcess.canReadLine()) {
      const auto page = QJsonDocument::fromJson(syncProcess.readLine()).object();
      if (page["headers"].isDouble() || page["started"].toBool()) { syncReport(page); continue; }
      if (!syncCanceled && page["headers"].isArray() && page["headers"].toArray().size() <= 50)
        emit syncPage(page.toVariantMap());
    }
  });
  connect(&process, &QProcess::readyReadStandardError, this, [this] {
    receiveProgress(process.readAllStandardError());
  });
  connect(&syncProcess, &QProcess::readyReadStandardError, this, [this] {
    syncProcess.setReadChannel(QProcess::StandardError);
    while (syncProcess.canReadLine()) {
      const auto row = QJsonDocument::fromJson(syncProcess.readLine()).object();
      // Older helpers send counts only on stderr.
      if (row["headers"].isDouble()) syncReport(row);
    }
    syncProcess.setReadChannel(QProcess::StandardOutput);
  });
  connect(&syncProcess, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
    finishSync(status == QProcess::NormalExit && code == 0);
  });
  connect(&syncProcess, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finishSync(false);
  });
  connect(this, &ProviderSetup::changed, this, [this] {
    if (refreshAfterSync && !pending) refresh();
  }, Qt::QueuedConnection);
  connect(&process, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
    finish(status == QProcess::NormalExit && code == 0,
           process.readAllStandardOutput(), process.readAllStandardError());
  });
  connect(&process, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
    if (e == QProcess::FailedToStart)
      finish(false, {}, {});
  });
}

ProviderSetup::~ProviderSetup() {
  closeWriter();
  viewProcess.disconnect(this);
  if (marking) {
    viewProcess.kill();
    viewProcess.waitForFinished(1000);
  }
  syncProcess.disconnect(this);
  stopSync();
  // Idle readers may still be exiting after their pipe was closed. Reap
  // them at teardown only, never while switching views or locking.
  for (auto *worker : findChildren<QProcess *>(QString(), Qt::FindDirectChildrenOnly)) {
    worker->disconnect(this);
    if (worker->state() == QProcess::NotRunning) continue;
    worker->kill();
    worker->waitForFinished(1000);
  }
  process.disconnect(this);
  if (!reading) cancel();
}

void ProviderSetup::syncReport(const QJsonObject &row) {
  if (syncCanceled) return;
  processed += row["headers"].toInt();
  detail.clear();
  for (const auto key : {"generation", "checked", "estimate", "minutes"})
    if (row.contains(key)) detail.insert(key, row[key].toVariant());
  emit syncProgress();
}

void ProviderSetup::setAlerts(bool enabled, bool quiet, bool details) {
  const QJsonObject next{{"enabled", enabled}, {"quiet", quiet}, {"details", details}};
  failedSave = !ProfileSettings::update(directory, "notifications", next);
  if (!failedSave)
    options = next.toVariantMap();
  emit alertsChanged();
}

// Cache recent replies for scrolling. The provider owns the disk cache.
void ProviderSetup::setFaviconDomains(const QVariantMap &domains) {
  iconDomains = domains;
  if (iconWorker && domains.isEmpty()) {
    iconWorker->disconnect(this);
    connect(iconWorker, &QProcess::finished, iconWorker, &QObject::deleteLater);
    iconWorker->kill();
    iconWorker = nullptr;
  }
  updateFavicons();
}

void ProviderSetup::updateFavicons() {
  QVariantMap next, missing;
  for (auto it = iconDomains.cbegin(); it != iconDomains.cend(); ++it) {
    if (auto *entry = iconCache.object(it.key()); entry && !entry->expiry.hasExpired()) {
      if (!entry->source.isEmpty()) next.insert(it.key(), entry->source);
    } else {
      missing.insert(it.key(), it.value());
    }
  }
  if (visibleIcons != next) {
    visibleIcons = next;
    emit faviconsChanged();
  }
  if (!iconWorker && !missing.isEmpty()) fetchFavicons(missing);
}

void ProviderSetup::fetchFavicons(const QVariantMap &batch) {
  // Never occupy the foreground reader or make the mailbox busy.
  auto *worker = new QProcess(this);
  iconWorker = worker;
  worker->setProcessEnvironment(process.processEnvironment());
  connect(worker, &QProcess::readyReadStandardOutput, this, [this, worker, batch] {
    while (worker->canReadLine()) {
      const auto reply = QJsonDocument::fromJson(worker->readLine()).object();
      const auto domain = reply["domain"].toString();
      if (!batch.contains(domain)) continue;
      const auto png = reply["png"].toString();
      const auto source = png.isEmpty() ? QString{} : "data:image/png;base64," + png;
      iconCache.insert(domain, new IconEntry{source, QDeadlineTimer(300000)});
    }
    updateFavicons();
  });
  const auto finish = [this, worker, batch] {
    worker->disconnect(this);
    worker->deleteLater();
    iconWorker = nullptr;
    // Back off on an unavailable profile or a failed helper.
    for (auto it = batch.cbegin(); it != batch.cend(); ++it) {
      if (auto *entry = iconCache.object(it.key()); !entry || entry->expiry.hasExpired())
        iconCache.insert(it.key(), new IconEntry{{}, QDeadlineTimer(30000)});
    }
    updateFavicons();
  };
  connect(worker, &QProcess::finished, this, finish);
  connect(worker, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) finish();
  });
  worker->start(program, {"provider", "desktop-favicons"});
  worker->write(QJsonDocument::fromVariant(batch).toJson(QJsonDocument::Compact));
  worker->closeWriteChannel();
}

void ProviderSetup::setImagePolicy(bool block, bool protect) {
  const QJsonObject next{{"blockImages", block}, {"blockPixels", protect}};
  imageSaveFailed = !ProfileSettings::update(directory, "reading", next);
  if (!imageSaveFailed) {
    blockRemote = block;
    protectPixels = protect;
  }
  emit imagePolicyChanged();
}

bool ProviderSetup::requestImages(const QString &account, const QString &id, const QString &generation, bool once) {
  if (!imageSupport() || pending || account.isEmpty() || id.isEmpty() || generation.isEmpty() || (blockRemote && !once))
    return false;
  request = {"read", account, id, "images"};
  const QJsonObject input{{"id", id}, {"generation", generation}, {"once", once}, {"blockPixels", protectPixels}};
  start({"provider", "desktop-images", account}, QJsonDocument(input).toJson(QJsonDocument::Compact));
  return true;
}

void ProviderSetup::refresh() {
  if (pending) {
    if (!request.isEmpty()) refreshAfterSync = true;
    return;
  }
  refreshAfterSync = false;
  if (!QFileInfo::exists(directory + "/connected.profile") &&
      !QFileInfo::exists(directory + "/readonly.sqlite")) {
    retireReader();
    unresolved = false;
    rows.clear();
    stale.clear();
    failure.clear();
    emit changed();
    return;
  }
  // An unreadable profile is different from a confirmed empty profile.
  unresolved = rows.isEmpty();
  start({"provider", "status", "--desktop"});
}

void ProviderSetup::add(const QString &alias, const QVariantMap &settings) {
  if (editBusy())
    return;
  static const QRegularExpression valid("^[A-Za-z0-9-]{1,40}$");
  if (!valid.match(alias).hasMatch()) {
    failure = "alias";
    emit changed();
    return;
  }
  closeWriter();
  adding = alias;
  start({"provider", "connect", alias},
        QJsonDocument(QJsonObject::fromVariantMap(settings)).toJson(QJsonDocument::Compact));
}

void ProviderSetup::receiveProgress(QByteArray data) {
  diagnostics.append(data);
  if ((request.value(0) == "read" || request.value(0) == "save-part") && !canceled) {
    while (diagnostics.contains('\n')) {
      const auto end = diagnostics.indexOf('\n');
      const auto line = diagnostics.left(end);
      const auto bytes = QJsonDocument::fromJson(line).object()["receivedBytes"].toInt();
      if (bytes > 0)
        emit progress(bytes);
      else if (line != "Fetching requested part")
        break;
      diagnostics.remove(0, end + 1);
    }
  }
}

// One request at a time. A complete JSON line means the Rust side has
// released its operation lock, so a slot may immediately start the next job.
void ProviderSetup::readFrame(const QJsonObject &frame) {
  readerIdle.stop();
  reading = true;
  if (!reader) {
    auto *worker = new QProcess(this);
    reader = worker;
    worker->setProcessEnvironment(process.processEnvironment());
    connect(worker, &QProcess::readyReadStandardError, this, [this, worker] {
      const auto data = worker->readAllStandardError();
      if (reader == worker && reading) receiveProgress(data);
    });
    connect(worker, &QProcess::readyReadStandardOutput, this, [this, worker] {
      if (reader != worker || !reading || canceled) return;
      reply.append(worker->readAllStandardOutput());
      if (!reply.endsWith('\n')) return;
      reading = false;
      readerIdle.start();
      finish(true, std::exchange(reply, {}), worker->readAllStandardError());
    });
    connect(worker, &QProcess::finished, this, [this, worker] { readerExited(worker); });
    connect(worker, &QProcess::errorOccurred, this, [this, worker](QProcess::ProcessError error) {
      if (error == QProcess::FailedToStart) readerExited(worker);
      else if (error == QProcess::WriteError || error == QProcess::ReadError) worker->kill();
    });
    worker->start(program, {"provider", "desktop-reader"});
  }
  if (reader) reader->write(QJsonDocument(frame).toJson(QJsonDocument::Compact) + '\n');
}

void ProviderSetup::readerExited(QProcess *worker) {
  worker->deleteLater();
  if (reader != worker) return;
  reader = nullptr;
  readerIdle.stop();
  reply.clear();
  if (std::exchange(reading, false))
    finish(false, {}, worker->readAllStandardError());
}

void ProviderSetup::retireReader() {
  readerIdle.stop();
  if (!reader) return;
  if (reading) {
    // A complete response might already be waiting in the pipe. Discard
    // it on service loss too, even if the UI did not initiate cancellation.
    disconnect(reader, &QProcess::readyReadStandardOutput, this, nullptr);
    reader->kill();
  } else {
    // Retire this pipe immediately. A new request may arrive before EOF.
    std::exchange(reader, nullptr)->closeWriteChannel();
  }
}

void ProviderSetup::start(const QStringList &args, QByteArray payload) {
  diagnostics.clear();
  pending = true;
  canceled = false;
  failure.clear();
  emit changed();
  const auto method = args.value(1);
  if (readerMode == ReaderMode::Persistent &&
      (method == "headers" || method == "browse" || method == "desktop-read")) {
    QJsonValue input = method == "headers" ? QJsonValue(args.value(3).toInt())
                                                : QJsonValue(QJsonDocument::fromJson(payload).object());
    if (method == "desktop-read") {
      auto body = input.toObject();
      body["blockPixels"] = protectPixels;
      input = body;
    }
    readFrame({{"method", method}, {"account", args.value(2)}, {"input", input}});
    return;
  }
  if (method != "status" && method != "desktop-images" && method != "preview-part" && method != "save-part")
    retireReader();
  process.start(program, args);
  if (!payload.isEmpty()) {
    process.write(payload);
    payload.fill(0);
  }
  process.closeWriteChannel();
}

QString ProviderSetup::draftId() const {
  return QUuid::createUuid().toString(QUuid::WithoutBraces);
}

bool ProviderSetup::draft(const QString &account, const QVariantMap &input) {
  const auto action = input.value("action").toString();
  const bool local = action == "checkpoint" || action == "save" || action == "discard";
  if (editBusy() || (syncing() && !local) || account.isEmpty() || (account == "*" && action != "list"))
    return false;
  request = {"draft", account, action, input.value("id").toString()};
  QStringList args{"provider", "draft", account};
  if (local) args.append("--local");
  start(args,
        QJsonDocument(QJsonObject::fromVariantMap(input)).toJson(QJsonDocument::Compact));
  return true;
}

// Use the writer slot, leaving the reader pipe free for navigation.
bool ProviderSetup::markViewed(const QString &account, const QString &generation, const QString &id) {
  if ((readerMode == ReaderMode::Persistent ? writerBusy() : busy()) ||
      account.isEmpty() || generation.isEmpty() || id.isEmpty()) return false;
  viewAccount = account;
  viewGeneration = generation;
  marking = true;
  if (readerMode == ReaderMode::Persistent) {
    sendWriterFrame("viewed", account, {{"generation", generation}, {"id", id}}, 0);
    return true;
  }
  emit changed();
  viewProcess.start(program, {"provider", "viewed", account});
  viewProcess.write(QJsonDocument(QJsonObject{{"generation", generation}, {"id", id}}).toJson(QJsonDocument::Compact));
  viewProcess.closeWriteChannel();
  return true;
}

// Only fixed categories may cross into QML. Diagnostics can contain mail data.
static QString providerFailure(const QByteArray &err) {
  if (err.contains("persistent profile") || err.contains("dedicated PLUNDER")) return "profile";
  if (err.contains("Stale")) return "stale";
  if (err.contains("Storage")) return "storage";
  if (err.contains("Offline")) return "offline";
  if (err.contains("already running")) return "busy";
  if (err.contains("Throttled")) return "throttled";
  if (err.contains("Missing")) return "missing";
  if (err.contains("Authorization")) return "authorization";
  return "invalid";
}

void ProviderSetup::finishView(bool success) {
  const auto result = QJsonDocument::fromJson(viewProcess.readAllStandardOutput()).object();
  viewResult(success, result, viewProcess.readAllStandardError());
}

void ProviderSetup::drainViews() {
  if (pendingViews.isEmpty()) return;
  if (writerBusy()) { viewDrain.start(); return; }
  const auto owner = pendingViews.firstKey();
  const auto generation = pendingViews.take(owner);
  sendWriterFrame("flush-views", owner, {{"generation", generation}}, 0);
}

void ProviderSetup::viewResult(bool success, const QJsonObject &result, const QByteArray &err) {
  success = success && result["generation"].toString() == viewGeneration &&
            result["badges"].isObject() && result["unread"].isDouble();
  if (success) {
    for (auto &row : rows) {
      auto counts = row.toMap();
      if (counts["account"] != viewAccount || counts["generation"] != viewGeneration) continue;
      counts["unread"] = result["unread"].toInt();
      counts["badges"] = result["badges"].toVariant();
      counts["inboxUnread"] = result["badges"].toObject()["inbox"].toInt();
      row = counts;
    }
  }
  if (success && readerMode == ReaderMode::Persistent && editProcess && !editProcess->property("retiring").toBool()) {
    pendingViews.insert(viewAccount, viewGeneration);
    viewDrain.start();
  }
  marking = false;
  emit viewSaved(success ? QString{} : providerFailure(err));
  emit changed();
}

void ProviderSetup::closeReader() {
  setFaviconDomains({});
  iconCache.clear();
  // The window calls this on lock or service loss. Close the input pipe so
  // an already dispatched edit can finish, but never reuse its session.
  retireReader();
  closeWriter();
}

void ProviderSetup::closeWriter() {
  viewDrain.stop();
  pendingViews.clear();
  editIdle.stop();
  if (!editProcess) return;
  if (writing) { editProcess->setProperty("retiring", true); editProcess->closeWriteChannel(); }
  else std::exchange(editProcess, nullptr)->closeWriteChannel();
}

void ProviderSetup::startWriter() {
  auto *worker = new QProcess(this);
  editProcess = worker;
  worker->setProcessEnvironment(process.processEnvironment());
  worker->setReadChannel(QProcess::StandardError);
  connect(worker, &QProcess::readyReadStandardError, this, [this, worker] {
    if (editProcess == worker) editProgress();
  });
  if (readerMode == ReaderMode::Persistent) {
    connect(worker, &QProcess::readyReadStandardOutput, this, [this, worker] {
      if (editProcess != worker || !writing) return;
      editReply.append(worker->readAllStandardOutput());
      if (!editReply.endsWith('\n')) return;
      if (worker->property("retiring").toBool()) {
        editProgress();
        editProcess = nullptr;
      } else editIdle.start();
      finishEdits(true);
    });
  }
  auto exited = [this, worker](bool success) {
    worker->deleteLater();
    if (editProcess != worker) return;
    editIdle.stop();
    // Detach before emitting mailReady. The next batch may start inline.
    if (writing) {
      editProgress();
      editReply.append(worker->readAllStandardOutput());
      editDiagnostics.append(worker->readAllStandardError());
    }
    editProcess = nullptr;
    if (writing) finishEdits(success && readerMode == ReaderMode::OneShot);
  };
  connect(worker, &QProcess::finished, this, [exited](int code, QProcess::ExitStatus status) {
    exited(status == QProcess::NormalExit && code == 0);
  });
  connect(worker, &QProcess::errorOccurred, this, [worker, exited](QProcess::ProcessError error) {
    if (error == QProcess::FailedToStart) exited(false);
    else if (error == QProcess::WriteError || error == QProcess::ReadError) worker->kill();
  });
  if (readerMode == ReaderMode::Persistent)
    worker->start(program, {"provider", "desktop-writer"});
  else
    worker->start(program, {"provider", editMethod, editAccount});
}

void ProviderSetup::editProgress() {
  while (editProcess && editProcess->canReadLine()) {
    const auto line = editProcess->readLine();
    const auto row = QJsonDocument::fromJson(line).object();
    const int count = row["updated"].toInt();
    const int index = row["index"].toInt(count - 1);
    if (count == editIndexes.size() + 1 && index >= 0 && index < editCount && !editIndexes.contains(index)) {
      editIndexes.append(index);
      emit editsUpdated(count);
    } else {
      editDiagnostics.append(line);
    }
  }
}

void ProviderSetup::finishEdits(bool success) {
  if (!writing) return;
  editProgress();
  const auto err = editDiagnostics;
  auto result = QJsonDocument::fromJson(std::exchange(editReply, {})).object();
  const auto owner = editAccount;
  const auto version = editGeneration;
  const auto method = editMethod;
  if (method == "viewed") {
    writing = false;
    viewResult(success, result, err);
    return;
  }
  if (method == "flush-views") {
    writing = false;
    if (success && editProcess && result["generation"].toString() == version && result["more"].toBool())
      pendingViews.insert(owner, version);
    if (!pendingViews.isEmpty()) viewDrain.start();
    emit changed();
    return;
  }
  const bool valid = result["generation"].toString() == version &&
      (result.value("updated").toInt() == editCount || (method == "local-label" && editCount == 1 && !result.contains("updated")));
  result["confirmedIndexes"] = QJsonArray::fromVariantList(editIndexes);
  const auto problem = !success ? providerFailure(err) : valid ? QString{} : QStringLiteral("invalid");
  writing = false;
  emit changed();
  emit mailReady(method, owner, version, result.toVariantMap(), problem);
}

bool ProviderSetup::edit(const QString &account, const QVariantMap &change) {
  if (writerBusy() || account.isEmpty() || account == "*") return false;
  const int count = change.contains("ids") ? change.value("ids").toList().size() : 1;
  if (count < 1 || count > 100) return false;
  sendWriterFrame(change.contains("label") ? "local-label" : "edit", account, change, count);
  return true;
}

void ProviderSetup::sendWriterFrame(const QString &method, const QString &account, const QVariantMap &change, int count) {
  editMethod = method;
  editAccount = account;
  editGeneration = change.value("generation").toString();
  editCount = count;
  editIndexes.clear();
  editDiagnostics.clear();
  writing = true;
  emit changed();
  editIdle.stop();
  if (!editProcess) startWriter();
  if (!editProcess) return;
  const auto input = QJsonObject::fromVariantMap(change);
  if (readerMode == ReaderMode::Persistent) {
    const QJsonObject frame{{"account",account},{"method",editMethod},{"input",input}};
    editProcess->write(QJsonDocument(frame).toJson(QJsonDocument::Compact) + '\n');
  } else {
    editProcess->write(QJsonDocument(input).toJson(QJsonDocument::Compact));
    editProcess->closeWriteChannel();
  }
}

QString ProviderSetup::pickAttachment() {
  return QFileDialog::getOpenFileName(nullptr, tr("Attach a file"), {}, {}, nullptr,
                                      QFileDialog::DontResolveSymlinks);
}

QString ProviderSetup::exportPath(const QString &name) {
  return QFileDialog::getSaveFileName(nullptr, tr("Save attachment as a new file"), QFileInfo(name).fileName());
}

bool ProviderSetup::transferPart(const QString &account, const QVariantMap &options, bool approved) {
  if (busy() || account.isEmpty()) return false;
  const QString action = approved ? "upload-part" : "review-upload";
  request = {action, account, options.value("id").toString()};
  start({"provider", action, account},
        QJsonDocument(QJsonObject::fromVariantMap(options)).toJson(QJsonDocument::Compact));
  return true;
}

bool ProviderSetup::previewPart(const QString &account, const QVariantMap &options) {
  if (pending || account.isEmpty()) return false;
  request = {"preview-part", account, options.value("id").toString()};
  start({"provider", "preview-part", account},
        QJsonDocument(QJsonObject::fromVariantMap(options)).toJson(QJsonDocument::Compact));
  return true;
}

bool ProviderSetup::savePart(const QString &account, const QVariantMap &options) {
  if (pending || account.isEmpty() || options.value("path").toString().isEmpty())
    return false;
  request = {"save-part", account, options.value("id").toString()};
  start({"provider", "save-part", account},
        QJsonDocument(QJsonObject::fromVariantMap(options)).toJson(QJsonDocument::Compact));
  return true;
}

bool ProviderSetup::browse(const QString &account, const QVariantMap &filters) {
  if (pending || account.isEmpty())
    return false;
  if (filters.value("preview").toBool())
    request = {"preview-smart", account, filters.value("token").toString()};
  else
    request = {"headers", account, filters.value("selection").toBool() ? "selection" : "filtered"};
  start({"provider", "browse", account},
        QJsonDocument(QJsonObject::fromVariantMap(filters)).toJson(QJsonDocument::Compact));
  return true;
}

bool ProviderSetup::mail(const QString &operation, const QString &account,
                         const QString &argument, const QString &generation) {
  if (operation == "refresh-body" && !pending && !account.isEmpty()) {
    request = {"read", account, argument};
    start({"provider", "desktop-read", account},
          QJsonDocument(QJsonObject{{"id", argument}, {"generation", generation}, {"refresh", true}}).toJson(QJsonDocument::Compact));
    return true;
  }
  if (pending || account.isEmpty() ||
      (operation != "headers" && operation != "read"))
    return false;
  request = {operation, account, argument};
  if (operation == "read") {
    start({"provider", "desktop-read", account},
          QJsonDocument(QJsonObject{{"id", argument}, {"generation", generation}}).toJson(QJsonDocument::Compact));
    return true;
  }
  start({"provider", operation, account, argument});
  return true;
}

void ProviderSetup::startSync(const QStringList &args, const QVariantMap &view) {
  syncCanceled = false;
  syncPending = true;
  processed = 0;
  detail.clear();
  emit syncProgress();
  emit changed();
  syncProcess.start(program, args);
  if (!view.isEmpty())
    syncProcess.write(QJsonDocument::fromVariant(view).toJson(QJsonDocument::Compact));
  syncProcess.closeWriteChannel();
}

bool ProviderSetup::discoverArchive(const QString &account, const QString &generation) {
  if (busy() || account.isEmpty() || generation.isEmpty()) return false;
  startSync({"provider", "discover-archive", account, generation}, {});
  return true;
}

bool ProviderSetup::sync(const QString &account, const QVariantMap &view) {
  if (busy() || account.isEmpty()) return false;
  startSync({"provider", "sync", account, "--desktop"}, view);
  return true;
}

void ProviderSetup::poll(const QVariantMap &view, bool mailOnly) {
  if (writing || marking || syncing() || (pending && request.value(0) != "read" && request.value(0) != "headers"))
    return;
  for (const auto &row : rows) {
    const auto account = row.toMap();
    const auto next = account.value("nextSync");
    const auto mode = account.value("policy").toMap().value("mode").toString();
    const bool due = next.isValid() ? !next.isNull() && next.toLongLong() <= QDateTime::currentSecsSinceEpoch()
                                    : !mailOnly && (mode == "poll" || mode == "realtime");
    if (due || (!mailOnly && account.value("scheduled").toBool())) {
      QStringList args{"provider", mailOnly ? "poll" : "tick"};
      if (!view.isEmpty()) args.append("--desktop");
      startSync(args, view);
      return;
    }
  }
}

void ProviderSetup::stopSync() {
  if (syncPending) {
    syncCanceled = true;
    syncProcess.kill();
  }
}

void ProviderSetup::serviceProgress(bool running, int headers, bool failed, bool refreshCounts, const QVariantMap &progress) {
  const bool changedState = serviceSync != running;
  serviceSync = running;
  if (running) {
    processed = headers;
    detail = progress;
    emit syncProgress();
  }
  if (changedState) emit changed();
  if (!running && refreshCounts) {
    emit syncStopped(failed);
    if (pending) refreshAfterSync = true;
    else refresh();
  }
}

void ProviderSetup::finishSync(bool success) {
  if (!syncPending) return;
  syncPending = false;
  emit syncStopped(!success && !syncCanceled);
  // Finish a foreground download before refreshing account counts.
  if (pending) {
    refreshAfterSync = true;
    emit changed();
  } else {
    refresh();
  }
}

void ProviderSetup::manage(const QString &account, const QVariantMap &settings) {
  if (editBusy())
    return;
  const auto action = settings.value("action").toString();
  if (action == "sender" && stale.contains(account)) {
    emit mailReady("manage", account, action, {}, "stale");
    refresh();
    return;
  }
  closeWriter();
  request = {"manage", account, action};
  start({"provider", "manage", account},
        QJsonDocument(QJsonObject::fromVariantMap(settings)).toJson(QJsonDocument::Compact));
}

void ProviderSetup::cancel() {
  if (reading) {
    canceled = true;
    retireReader();
    return;
  }
  if (request.value(0) == "upload-part" || request.value(0) == "save-part" || request.value(0) == "draft" || (request.value(0) == "manage"
      && request.value(2) != "reauthorize" && request.value(2) != "enable-edits"))
    return;
  if (pending && (!adding.isEmpty() || !request.isEmpty())) {
    canceled = true;
    process.kill();
  }
}

void ProviderSetup::finish(bool success, QByteArray out, QByteArray err) {
  if (!pending)
    return;
  pending = false;
  const auto alias = std::exchange(adding, {});
  const auto completed = std::exchange(request, {});
  err.prepend(diagnostics);
  diagnostics.clear();
  if (canceled) {
    if (!alias.isEmpty())
      refresh();
    else
      emit changed();
    return;
  }
  if (!success) failure = providerFailure(err);
  if (!completed.isEmpty()) {
    auto result = QJsonDocument::fromJson(out).object();
    const bool imageRequest = completed[0] == "read" && completed.value(3) == "images";
    const auto images = result.take("images").toObject();
    if (success && completed[0] == "headers") {
      if (result["account"].toString() != completed[1] || !result["headers"].isArray()) {
        failure = "invalid";
      } else if (completed[2] != "filtered" && completed[2] != "selection") {
        for (auto &row : rows) {
          if (row.toMap()["account"].toString() == completed[1]) {
            auto counts = row.toMap();
            for (const auto &key : {"status", "total", "unread"})
              counts.insert(key, result[key].toVariant());
            row = counts;
          }
        }
      }
    } else if (success && completed[0] == "draft") {
      if (completed[2] == "list") {
        if (!result["headers"].isArray())
          failure = "invalid";
      } else if (result["id"].toString() != completed[3] || !result["revision"].isDouble()
                 || (completed[2] == "open" && !result["content"].isObject())) {
        failure = "invalid";
      }
    } else if (success && completed[0] == "save-part" && !result["saved"].toBool()) {
      failure = "invalid";
    } else if (success && completed[0] == "read" && !(imageRequest ? result["document"].isString() : result["text"].isString())) {
      failure = "invalid";
    }
    const auto problem = std::exchange(failure, {});
    // A failed status read keeps the cached mailbox usable, but cannot
    // authorize another change from the obsolete sender sheet.
    if (completed[0] == "manage" && completed.value(2) == "sender" &&
        problem == "stale" && !stale.contains(completed[1]))
      stale.append(completed[1]);
    emit changed();
    // Only opaque, short-lived URLs cross the QML boundary.
    const auto document = result.take("document").toString();
    result.remove("htmlUrl");
#ifndef PLUNDER_WEBENGINE
    result.remove("refreshHtml");
#endif
    if (imageRequest) result["imageResult"] = true;
    if (imageRequest || !images.isEmpty()) result["shown"] = images.size();
    if (success && problem.isEmpty() && completed[0] == "read" && !document.isEmpty()
        && (!imageRequest || !images.isEmpty()))
      result["htmlUrl"] = stageHtml(renderer, this, document, images);
    emit mailReady(completed[0], completed[1], completed.value(2), result.toVariantMap(), problem);
    if (completed[0] == "manage" && (success || problem == "stale"))
      refresh();
    return;
  }
  if (!success) {
    emit changed();
    return;
  }
  if (!alias.isEmpty()) {
    emit added();
    refresh();
    return;
  } else {
    QVariantList updated;
    bool summary = false;
    QStringList names;
    for (const auto &line : out.split('\n')) {
      if (line.trimmed().isEmpty())
        continue;
      const auto row = QJsonDocument::fromJson(line).object();
      if (row.value("unified").toBool() && !row.contains("account") && !summary) {
        summary = true;
        continue;
      }
      const auto name = row.value("account").toString();
      if (name.isEmpty() || names.contains(name) ||
          (stale.contains(name) && row.value("generation").toString().isEmpty())) {
        failure = "invalid";
        emit changed();
        return;
      }
      names.append(name);
      updated.append(row.toVariantMap());
    }
    if (updated.isEmpty() && !summary) {
      failure = "invalid";
      emit changed();
      return;
    }
    unresolved = false;
    stale.clear();
    rows = updated;
  }
  emit changed();
  emit accountsLoaded();
}
