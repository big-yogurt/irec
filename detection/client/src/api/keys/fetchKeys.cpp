#include "ApiClient.hpp"

void ApiClient::fetchKeys()
{
    sendRequest("GET", m_baseUrl + "/api/keys");
}
