#include "ApiClient.hpp"

void ApiClient::deactivateCamera(const QString &externalId)
{
    sendRequest("DELETE", m_baseUrl + "/api/cameras/" + externalId);
}
