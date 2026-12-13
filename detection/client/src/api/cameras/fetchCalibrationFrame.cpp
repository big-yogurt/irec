#include "ApiClient.hpp"
#include <QUrl>

void ApiClient::fetchCalibrationFrame(const QString &id)
{
    sendRequest("GET", m_baseUrl + "/api/cameras/" + QUrl::toPercentEncoding(id) + "/calibration/frame");
}
