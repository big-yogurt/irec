#include "ApiClient.hpp"

void ApiClient::inspectFile(const QByteArray &bytes, bool recover, qint64 generation)
{
    sendRequest("POST", m_baseUrl + "/api/inspect",
                QJsonObject{{"image_base64", QString::fromLatin1(bytes.toBase64())},
                            {"recover", recover},
                            {"generation", generation}});
}
