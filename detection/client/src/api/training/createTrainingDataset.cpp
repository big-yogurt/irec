#include "ApiClient.hpp"

void ApiClient::createTrainingDataset(const QString &target, const QString &label)
{
    sendRequest("POST", m_baseUrl + "/api/training/datasets",
                QJsonObject{{"target", target}, {"label", label}});
}
