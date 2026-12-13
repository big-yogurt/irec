#include "ApiClient.hpp"

void ApiClient::fetchSession()
{
    sendRequest("GET", m_baseUrl + "/api/session");
}
