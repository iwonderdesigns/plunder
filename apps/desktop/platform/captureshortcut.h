#pragma once

#include <QKeySequence>
#include <QObject>
#include <QVariant>
#include <algorithm>

// Offscreen captures activate the first enabled Shortcut matching the key.
// QML keeps a single sequence and the list of alternatives separately.
inline bool activateCaptureShortcut(QObject *root, const QKeySequence &key) {
  if (key.isEmpty() || key[0].key() == Qt::Key_unknown)
    return false;
  const auto matches = [&key](const QVariant &sequence) {
    return QKeySequence(sequence.toString()) == key;
  };
  for (auto *shortcut : root->findChildren<QObject *>()) {
    if (!shortcut->inherits("QQuickShortcut") ||
        !shortcut->property("enabled").toBool())
      continue;
    const auto alternatives = shortcut->property("sequences").toList();
    if (matches(shortcut->property("sequence")) ||
        std::any_of(alternatives.cbegin(), alternatives.cend(), matches))
      return QMetaObject::invokeMethod(shortcut, "activated");
  }
  return false;
}
