#include "ApiClient.hpp"

void ApiClient::setThresholds(float confidence, float sharpness, int version)
{
    QJsonObject body;
    body["confidence"] = confidence;
    body["sharpness"] = sharpness;
    body["version"] = version;
    sendRequest("PUT", m_baseUrl + "/api/thresholds", body);
}
