#include "ApiClient.hpp"

void ApiClient::renewKey(qint64 id, qint64 expiresAt)
{
    sendRequest("PUT", m_baseUrl + "/api/keys/" + QString::number(id),
                QJsonObject{{"expires_at", expiresAt}});
}
