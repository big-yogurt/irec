#include "ApiClient.hpp"

void ApiClient::revokeKey(qint64 id)
{
    sendRequest("DELETE", m_baseUrl + "/api/keys/" + QString::number(id));
}
