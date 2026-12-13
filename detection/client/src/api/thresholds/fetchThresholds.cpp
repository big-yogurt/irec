#include "ApiClient.hpp"

void ApiClient::fetchThresholds()
{
    sendRequest("GET", m_baseUrl + "/api/thresholds");
}
