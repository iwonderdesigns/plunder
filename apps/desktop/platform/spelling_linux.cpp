#include "draftformats.h"

#ifdef PLUNDER_ENCHANT
#include <enchant.h>
#include <QLocale>
#include <QTextBoundaryFinder>
#include <QFutureWatcher>
#include <QtConcurrent/QtConcurrentRun>

bool DraftFormats::spellingAvailable() const { return true; }

struct Match {
  int offset = -1;
  int length = 0;
  QStringList guesses;
};

static Match check(const QString &text, int start) {
  Match result;
  if (start < 0 || start >= text.size()) return result;
  auto *broker = enchant_broker_init();
  if (!broker) return {-2, 0, {}};
  const auto language = QLocale::system().name().toUtf8();
  auto *dict = enchant_broker_request_dict(broker, language.constData());
  if (!dict) {
    enchant_broker_free(broker);
    return {-2, 0, {}};
  }
  QTextBoundaryFinder words(QTextBoundaryFinder::Word, text);
  words.setPosition(start);
  for (int begin = start; begin < text.size();) {
    const auto reasons = words.boundaryReasons();
    const int end = words.toNextBoundary();
    if (end <= begin) break;
    if (reasons.testFlag(QTextBoundaryFinder::StartOfItem) && text.at(begin).isLetter()) {
      const auto word = text.mid(begin, end - begin).toUtf8();
      const int status = enchant_dict_check(dict, word.constData(), word.size());
      if (status < 0) { result.offset = -2; break; }
      if (status > 0) {
        result.offset = begin;
        result.length = end - begin;
        size_t count = 0;
        auto **list = enchant_dict_suggest(dict, word.constData(), word.size(), &count);
        if (list) {
          for (size_t i = 0; i < count && i < 3; ++i)
            result.guesses.append(QString::fromUtf8(list[i]));
          enchant_dict_free_string_list(dict, list);
        }
        break;
      }
    }
    begin = end;
  }
  enchant_broker_free_dict(broker, dict);
  enchant_broker_free(broker);
  return result;
}

void DraftFormats::checkSpelling(const QString &text, int start, int request) {
  auto *watcher = new QFutureWatcher<Match>(this);
  connect(watcher, &QFutureWatcher<Match>::finished, this, [this, watcher, request] {
    const auto result = watcher->result();
    watcher->deleteLater();
    emit spellingReady(request, result.offset, result.length, result.guesses);
  });
  watcher->setFuture(QtConcurrent::run(check, text, start));
}
#else
bool DraftFormats::spellingAvailable() const { return false; }
void DraftFormats::checkSpelling(const QString &, int, int) {}
#endif
