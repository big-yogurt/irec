#include "ApiClient.hpp"

void ApiClient::fetchTrainingJobs()
{
    sendRequest("GET", m_baseUrl + "/api/training/jobs");
}
