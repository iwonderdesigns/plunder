#pragma once
#include <QTextBlock>
#include <QTextDocument>

// Only emit escaped text, emphasis and explicit line breaks to the preview.
// The scratch document must never load files or network resources.
class DraftFormats final : public QObject {
  Q_OBJECT
  class Document final : public QTextDocument {
    QVariant loadResource(int, const QUrl &) override { return {}; }
  };
public:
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
    if (to == "plain")
      return doc.toPlainText();
    const bool preview = to == "preview";
    QString out;
    for (auto block = doc.begin(); block.isValid(); block = block.next()) {
      if (block != doc.begin())
        out += '\n';
      if (block.textList())
        out += "- ";
      for (auto it = block.begin(); !it.atEnd(); ++it) {
        const auto fragment = it.fragment();
        auto text = fragment.text().replace(QChar::LineSeparator, '\n');
        if (preview)
          text = text.toHtmlEscaped();
        const auto style = fragment.charFormat();
        if (style.fontItalic())
          text = to == "markdown" ? "_" + text + "_" : "<i>" + text + "</i>";
        if (style.fontWeight() >= QFont::Bold)
          text = to == "markdown" ? "**" + text + "**" : "<b>" + text + "</b>";
        out += text;
      }
    }
    return preview ? out.replace("\n", "<br>") : out;
  }
};
