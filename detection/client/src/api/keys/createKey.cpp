#include "ApiClient.hpp"

void ApiClient::createKey(const QString &role, const QString &ownerLabel, qint64 expiresAt,
                          const QStringList &cameras)
{
    QJsonObject body;
    body["role"] = role;
    body["owner_label"] = ownerLabel;
    if (expiresAt > 0) body["expires_at"] = expiresAt;
    if (!cameras.isEmpty()) body["cameras"] = QJsonArray::fromStringList(cameras);
    sendRequest("POST", m_baseUrl + "/api/keys", body);
}
