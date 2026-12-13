#include "ApiClient.hpp"

void ApiClient::publishTrainingJob(qint64 id)
{
    sendRequest("POST", m_baseUrl + "/api/training/jobs/" + QString::number(id) + "/publish");
}
