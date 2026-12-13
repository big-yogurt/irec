#include "ApiClient.hpp"

void ApiClient::fetchThresholds(const QString &camera)
{
    const auto path = camera.isEmpty() ? QString("/api/thresholds")
        : QString("/api/cameras/") + QUrl::toPercentEncoding(camera) + "/thresholds";
    sendRequest("GET", m_baseUrl + path);
}
