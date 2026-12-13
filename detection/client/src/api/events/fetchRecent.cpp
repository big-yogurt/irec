#include "ApiClient.hpp"
#include <QUrlQuery>

void ApiClient::resetJournal()
{
    ++m_recentGeneration;
    m_fetchingRecent = false;
    m_cursor = -1;
}

void ApiClient::fetchRecent(const QString &camera)
{
    if (m_cursorCamera != camera)
    {
        m_cursorCamera = camera;
        resetJournal();
    }
    if (m_fetchingRecent)
        return;
    QUrlQuery query;
    query.addQueryItem("limit", "100");
    if (!camera.isEmpty())
        query.addQueryItem("camera", camera);
    if (m_cursor >= 0)
        query.addQueryItem("after_revision", QString::number(m_cursor));
    m_fetchingRecent = true;
    sendRequest("GET", m_baseUrl + "/api/events?" + query.toString(), {}, m_recentGeneration);
}
