#include "ApiClient.hpp"
#include <QUrlQuery>

void ApiClient::fetchEvents(int limit, int offset, const QString &camera,
                             qint64 from, qint64 to)
{
    QUrlQuery query;
    query.addQueryItem("limit", QString::number(limit));
    query.addQueryItem("offset", QString::number(offset));
    if (!camera.isEmpty())
        query.addQueryItem("camera", camera);
    if (from > 0)
        query.addQueryItem("from", QString::number(from));
    if (to > 0)
        query.addQueryItem("to", QString::number(to));

    QString url = m_baseUrl + "/api/events?" + query.toString();
    resetJournal();
    sendRequest("GET", url, {}, m_recentGeneration);
}
