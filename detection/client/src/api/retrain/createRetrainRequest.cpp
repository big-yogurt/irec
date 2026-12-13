#include "ApiClient.hpp"

void ApiClient::createRetrainRequest(const QVector<qint64> &eventIds, const QString &comment)
{
    QJsonObject body;
    QJsonArray ids;
    for (qint64 id : eventIds)
        ids.append(id);
    body["event_ids"] = ids;
    body["comment"] = comment;
    sendRequest("POST", m_baseUrl + "/api/retrain", body);
}
