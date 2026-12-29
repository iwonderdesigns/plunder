#pragma once
#include <QString>

class MailRenderer;
class QObject;
void initializeMailRenderer();
QString stageHtml(MailRenderer *&renderer, QObject *owner, const QString &document);
