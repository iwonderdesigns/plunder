#pragma once
#include <QQuickWindow>

// Installed only on the main Cocoa mail window, before its first show.
class MailWindow : public QObject {
  Q_OBJECT
public:
  Q_INVOKABLE bool prepare(QQuickWindow *window);
  Q_INVOKABLE void doubleClick(QQuickWindow *window);

protected:
  bool eventFilter(QObject *watched, QEvent *event) override;
};
