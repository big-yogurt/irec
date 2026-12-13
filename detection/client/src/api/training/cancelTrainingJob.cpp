#include "ApiClient.hpp"

void ApiClient::cancelTrainingJob(qint64 id)
{
    sendRequest("POST", m_baseUrl + "/api/training/jobs/" + QString::number(id) + "/cancel");
}
