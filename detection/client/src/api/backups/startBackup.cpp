#include "ApiClient.hpp"

void ApiClient::startBackup()
{
    sendRequest("POST", m_baseUrl + "/api/backups");
}
