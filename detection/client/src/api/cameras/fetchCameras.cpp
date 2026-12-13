#include "ApiClient.hpp"

void ApiClient::fetchCameras()
{
    sendRequest("GET", m_baseUrl + "/api/cameras");
}
