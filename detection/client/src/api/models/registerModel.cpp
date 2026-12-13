#include "ApiClient.hpp"

void ApiClient::registerModel(const QString &checksum, const QString &filePath,
                               const QString &inputShape, const QString &outputShape)
{
    QJsonObject body;
    body["checksum"] = checksum;
    body["file_path"] = filePath;
    body["input_shape"] = inputShape;
    body["output_shape"] = outputShape;
    sendRequest("POST", m_baseUrl + "/api/models", body);
}
