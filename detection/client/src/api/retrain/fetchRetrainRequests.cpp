#include "ApiClient.hpp"

void ApiClient::fetchRetrainRequests()
{
    sendRequest("GET", m_baseUrl + "/api/retrain");
}
