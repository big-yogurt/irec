#include "ApiClient.hpp"
#include <QUrl>

void ApiClient::calibrateCamera(const QString &id, const QJsonArray &zone)
{
    sendRequest("POST", m_baseUrl + "/api/cameras/" + QUrl::toPercentEncoding(id) + "/calibration",
                QJsonObject{{"zone", zone}, {"exposure_confirmed", true}, {"position_confirmed", true}});
}
