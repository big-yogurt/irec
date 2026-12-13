#include "ApiClient.hpp"

void ApiClient::publishModel(qint64 id, const QString &controlImage)
{
    sendRequest("POST", m_baseUrl + "/api/models/" + QString::number(id) + "/publish",
                QJsonObject{{"control_image", controlImage}});
}
