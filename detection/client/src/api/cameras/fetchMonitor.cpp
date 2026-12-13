#include "ApiClient.hpp"

void ApiClient::fetchMonitor(const QString &id)
{
    if (m_monitorBusy || id.isEmpty()) return;
    m_monitorBusy = true;
    sendRequest("GET", m_baseUrl + "/api/cameras/" + QUrl::toPercentEncoding(id) + "/monitor");
}
