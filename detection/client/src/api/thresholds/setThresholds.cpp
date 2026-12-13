#include "ApiClient.hpp"

void ApiClient::setThresholds(float confidence, float sharpness, int version, const QString &camera)
{
    QJsonObject body;
    body["confidence"] = confidence;
    body["sharpness"] = sharpness;
    body["version"] = version;
    const auto path = camera.isEmpty() ? QString("/api/thresholds")
        : QString("/api/cameras/") + QUrl::toPercentEncoding(camera) + "/thresholds";
    sendRequest("PUT", m_baseUrl + path, body);
}
