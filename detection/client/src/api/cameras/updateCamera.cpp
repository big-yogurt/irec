#include "ApiClient.hpp"

void ApiClient::updateCamera(const QString &externalId, int revision, const QString &address,
                             double processFps, double streamFps)
{
    QJsonObject body{{"expected_revision", revision}};
    if (!address.trimmed().isEmpty())
        body["address"] = address.trimmed();
    if (processFps > 0)
        body["process_fps"] = processFps;
    if (streamFps > 0)
        body["stream_fps"] = streamFps;
    sendRequest("PATCH", m_baseUrl + "/api/cameras/" + externalId, body);
}
