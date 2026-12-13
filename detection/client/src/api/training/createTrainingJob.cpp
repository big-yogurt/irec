#include "ApiClient.hpp"

void ApiClient::createTrainingJob(const QString &datasetId, const QString &target,
                                  const QString &mode, int epochs, qint64 fromJobId)
{
    QJsonObject body{{"dataset_id", datasetId},
                     {"target", target},
                     {"mode", mode},
                     {"epochs", epochs},
                     {"batch", 1},
                     {"imgsz", target == "recovery" ? 256 : 64},
                     {"device", "cpu"},
                     {"seed", 1}};
    if (fromJobId > 0)
        body.insert("from_job_id", fromJobId);
    sendRequest("POST", m_baseUrl + "/api/training/jobs", body);
}
