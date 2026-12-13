#include "ApiClient.hpp"

void ApiClient::fetchModels()
{
    sendRequest("GET", m_baseUrl + "/api/models");
}
