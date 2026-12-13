#include "ApiClient.hpp"
#include <QNetworkRequest>
#include <QUrl>
#include <QWebSocket>

void ApiClient::connectLive()
{
    if (m_socket->state()!=QAbstractSocket::UnconnectedState) return;
    QUrl url(m_baseUrl);
    if (localSession())
        url = QUrl(QString("ws://127.0.0.1:%1/").arg(m_localStreamPort));
    else
    {
        if (url.scheme()!="https") return;
        url.setScheme("wss");
        url.setPath("/live");
    }
    QNetworkRequest request(url);
    request.setRawHeader("x-api-key", m_apiKey.toUtf8());
    m_socket->open(request);
}
