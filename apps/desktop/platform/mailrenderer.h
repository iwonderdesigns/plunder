#pragma once
#include <QString>
#include <QJsonObject>

class MailRenderer;
class ProviderSetup;
void initializeMailRenderer();
QString stageHtml(MailRenderer *&renderer, ProviderSetup *owner, const QString &document, const QJsonObject &images);
