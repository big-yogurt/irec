#include "ApiClient.hpp"
#include <QNetworkRequest>
#include <QUrl>
#include <QWebSocket>

void ApiClient::connectLive()
{
    QUrl url(m_baseUrl);
    if (url.scheme() != "https" || m_socket->state() != QAbstractSocket::UnconnectedState)
        return;
    url.setScheme("wss");
    url.setPath("/live");
    QNetworkRequest request(url);
    request.setRawHeader("x-api-key", m_apiKey.toUtf8());
    m_socket->open(request);
}
