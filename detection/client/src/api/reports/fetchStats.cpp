#include "ApiClient.hpp"
#include <QUrlQuery>

void ApiClient::fetchStats(qint64 from, qint64 to)
{
    QUrlQuery query;
    if (from > 0)
        query.addQueryItem("from", QString::number(from));
    if (to > 0)
        query.addQueryItem("to", QString::number(to));

    QString url = m_baseUrl + "/api/stats";
    if (!query.isEmpty())
        url += "?" + query.toString();
    sendRequest("GET", url);
}
