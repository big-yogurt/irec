#include "ApiClient.hpp"
#include <QUrlQuery>

void ApiClient::fetchReport(qint64 from, qint64 to)
{
    QUrlQuery query;
    query.addQueryItem("from", QString::number(from));
    query.addQueryItem("to", QString::number(to));
    sendRequest("GET", m_baseUrl + "/api/report/export?" + query.toString());
}
