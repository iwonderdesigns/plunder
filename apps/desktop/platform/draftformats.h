#pragma once
#include <utility>
#include <QRegularExpression>
#include <QTextBlock>
#include <QTextList>
#include <QProcess>
#include <QFileInfo>
#include <QTextDocument>
#include <QUrl>

// Preview uses escaped text and fixed formatting tags only.
// The scratch document must never load files or network resources.
class DraftFormats : public QObject {
  Q_OBJECT
  Q_PROPERTY(bool spellingAvailable READ spellingAvailable CONSTANT)
  Q_PROPERTY(bool externalAvailable READ externalAvailable CONSTANT)
  const QString program;
  QProcess external;
  QByteArray output;
  static constexpr int limit = 2 * 1024 * 1024;
  qint64 pendingInput = 0;
  bool running = false;
  bool canceled = false;
  void readOutput() {
    // Keep one overflow byte as a rejection marker. Never append the
    // remainder of an oversized reply while the process is stopping.
    if (output.size() <= limit && external.bytesAvailable() > 0)
      output.append(external.read(limit + 1 - output.size()));
  }
  void complete(bool ok) {
    if (!running)
      return;
    running = false;
    readOutput();
    ok = ok && pendingInput == 0 && !canceled && !output.isEmpty() && output.size() <= limit
         && output.isValidUtf8() && !output.contains('\0');
    auto text = ok ? QString::fromUtf8(output) : QString();
    // Match the line separators used by the editor and its checkpoints.
    text.replace("\r\n", "\n").replace('\r', '\n');
    text.replace(QChar::LineSeparator, '\n').replace(QChar::ParagraphSeparator, '\n');
    output.clear();
    // A UTF-8 byte order mark alone decodes to an empty document.
    emit externalFinished(ok && !text.isEmpty(), text);
  }
  class Document final : public QTextDocument {
    QVariant loadResource(int, const QUrl &) override { return {}; }
  };
public:
  virtual bool spellingAvailable() const;
  Q_INVOKABLE virtual void checkSpelling(const QString &text, int start, int request);
  Q_SIGNAL void spellingReady(int request, int offset, int length, QStringList guesses);
  explicit DraftFormats(QString path = qEnvironmentVariable("PLUNDER_DRAFT_EDITOR"))
      : program(std::move(path)) {
    external.setStandardErrorFile(QProcess::nullDevice());
    connect(&external, &QProcess::bytesWritten, this, [this](qint64 count) {
      pendingInput -= count;
    });
    connect(&external, &QProcess::readyReadStandardOutput, this, [this] {
      readOutput();
      if (output.size() > limit)
        stopExternal();
    });
    connect(&external, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
      complete(code == 0 && status == QProcess::NormalExit);
    });
    connect(&external, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
      if (e == QProcess::FailedToStart)
        complete(false);
      else if (e == QProcess::WriteError || e == QProcess::ReadError)
        stopExternal();
    });
  }
  ~DraftFormats() override {
    external.disconnect(this);
    if (running)
      stopExternal();
  }
  bool externalAvailable() const {
    const QFileInfo file(program);
    return file.isAbsolute() && file.isFile() && file.isExecutable();
  }
  Q_INVOKABLE void stopExternal() {
    canceled = true;
    external.kill();
  }
  // Only the configured executable can start. Mail never supplies command
  // arguments, and neither standard stream is written to a temporary file.
  Q_INVOKABLE void editExternal(const QString &body) {
    if (running || !externalAvailable() || body.size() > limit ||
        !body.isValidUtf16() || body.contains(QChar::Null)) {
      emit externalFinished(false, {});
      return;
    }
    const auto bytes = body.toUtf8();
    if (bytes.size() > limit) {
      emit externalFinished(false, {});
      return;
    }
    running = true;
    canceled = false;
    pendingInput = bytes.size();
    external.start(program, QStringList{});
    if (running) {
      external.write(bytes);
      external.closeWriteChannel();
    }
  }
  Q_SIGNAL void externalFinished(bool ok, const QString &body);
  Q_INVOKABLE QString convert(const QString &source, const QString &from, const QString &to) const {
    Document doc;
    if (from == "markdown")
      doc.setMarkdown(source, QTextDocument::MarkdownFeatures(QTextDocument::MarkdownDialectGitHub) | QTextDocument::MarkdownNoHTML);
    else if (from == "rich") {
      // Limit author markup to our inline tools. Preserve all other tags as text.
      auto text = source.toHtmlEscaped().replace("\n", "<br>");
      for (const auto &tag : {"b", "/b", "i", "/i"})
        text.replace(QString("&lt;%1&gt;").arg(tag), QString("<%1>").arg(tag));
      doc.setHtml("<pre>" + text + "</pre>");
    } else
      doc.setPlainText(source);
    if (to == "plain" && from != "markdown")
      return doc.toPlainText();
    const bool preview = to == "preview";
    QString out;
    for (auto block = doc.begin(); block.isValid(); block = block.next()) {
      if (block != doc.begin())
        out += '\n';
      const int level = block.blockFormat().intProperty(QTextFormat::BlockQuoteLevel);
      const QString quote = level > 0 ? QString(level, '>') + " " : QString();
      out += preview ? quote.toHtmlEscaped() : quote;
      if (const auto *list = block.textList()) {
        // QTextDocument stores the marker separately from the block text.
        const auto format = list->format();
        const auto spaces = qMax(0, format.indent() - 1) * 2;
        out += QString(spaces, preview ? QChar(QChar::Nbsp) : QChar(' '));
        out += format.style() == QTextListFormat::ListDecimal
            ? list->itemText(block).toHtmlEscaped() + " " : "- ";
        const auto marker = block.blockFormat().marker();
        if (marker == QTextBlockFormat::MarkerType::Checked)
          out += "[x] ";
        else if (marker == QTextBlockFormat::MarkerType::Unchecked)
          out += "[ ] ";
      }
      QString href, label;
      auto finishLink = [&] {
        if (href.isEmpty())
          return;
        const QUrl url(href, QUrl::StrictMode);
        if (href != label && url.isValid() && !url.host().isEmpty() && url.userInfo().isEmpty()
            && (url.scheme() == "https" || url.scheme() == "http"))
          out += " (" + (preview ? href.toHtmlEscaped() : href) + ")";
        href.clear();
        label.clear();
      };
      for (auto it = block.begin(); !it.atEnd(); ++it) {
        const auto fragment = it.fragment();
        auto text = fragment.text().replace(QChar::LineSeparator, '\n');
        const auto style = fragment.charFormat();
        if (style.isImageFormat()) {
          // Keep the description, never the path or a live image.
          text = style.stringProperty(QTextFormat::ImageAltText);
          if (text.isEmpty())
            text = tr("[Image]");
        }
        if (!quote.isEmpty())
          text.replace("\n", "\n" + quote);
        if (from == "markdown" && to != "markdown") {
          // A single Markdown link may span multiple styled fragments.
          if (style.anchorHref() != href) {
            finishLink();
            href = style.anchorHref();
          }
          if (!href.isEmpty())
            label += text;
          if (to == "plain") {
            out += text;
            continue;
          }
        }
        if (preview)
          text = text.toHtmlEscaped();
        if (to == "markdown") {
          // Escape literal delimiters before adding our own emphasis markers.
          QString literal;
          for (const auto c : std::as_const(text)) {
            if (QStringLiteral("\\`*_[]~<>|&").contains(c))
              literal += '\\';
            literal += c;
          }
          text = literal;
        }
        const bool bold = style.fontWeight() >= QFont::Bold;
        if (to == "markdown" && (bold || style.fontItalic())) {
          // Whitespace inside a delimiter prevents Markdown emphasis.
          // Asterisks also work inside a word, unlike underscores.
          const QString marker((bold ? 2 : 0) + (style.fontItalic() ? 1 : 0), '*');
          auto lines = text.split('\n');
          for (auto &line : lines) {
            const auto content = line.trimmed();
            if (content.isEmpty())
              continue;
            const auto start = line.indexOf(content);
            line.insert(start + content.size(), marker);
            line.insert(start, marker);
          }
          text = lines.join('\n');
        } else {
          if (preview && from == "markdown" &&
              (style.fontFixedPitch() || block.blockFormat().hasProperty(QTextFormat::BlockCodeLanguage))) {
            text.replace("\t", "    ").replace(' ', QChar::Nbsp);
            text = "<code>" + text + "</code>";
          }
          if (preview && style.fontStrikeOut())
            text = "<s>" + text + "</s>";
          if (style.fontItalic())
            text = "<i>" + text + "</i>";
          if (bold)
            text = "<b>" + text + "</b>";
        }
        out += text;
      }
      finishLink();
    }
    if (to == "markdown" && from != "markdown") {
      auto lines = out.split('\n');
      // Escape block punctuation only at a line start. Keep inline
      // punctuation (including decimals and hyphenated names) readable.
      static const QRegularExpression marker(
          QStringLiteral(R"(^ {0,3}(?:[0-9]{1,9}([.)])(?=\s|$)|([#=+-])))"));
      for (auto &line : lines) {
        const auto match = marker.match(line);
        if (match.hasMatch())
          line.insert(match.capturedStart(match.lastCapturedIndex()), '\\');
      }
      // A Markdown soft break renders as a space. Keep line breaks in
      // addresses and signatures without adding spaces on blank lines.
      for (qsizetype i = 1; i < lines.size(); ++i)
        if (!lines.at(i - 1).trimmed().isEmpty() && !lines.at(i).trimmed().isEmpty())
          lines[i - 1] += "  ";
      return lines.join('\n');
    }
    return preview ? out.replace("\n", "<br>") : out;
  }
};
