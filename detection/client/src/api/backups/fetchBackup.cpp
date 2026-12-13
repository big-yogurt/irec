#include "ApiClient.hpp"
#include <QUrl>

void ApiClient::fetchBackup(const QString &id)
{
    sendRequest("GET", m_baseUrl + "/api/backups/" + QUrl::toPercentEncoding(id));
}
