#include "ApiClient.hpp"

void ApiClient::createCamera(const QString &externalId, const QString &kind,
                              const QString &displayName, const QString &partType, const QString &address)
{
    QJsonObject body;
    body["external_id"] = externalId;
    body["kind"] = kind;
    body["display_name"] = displayName;
    body["part_type"] = partType;
    if (!address.isEmpty()) body["address"] = address;
    sendRequest("POST", m_baseUrl + "/api/cameras", body);
}
