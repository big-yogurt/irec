#include "ApiClient.hpp"

void ApiClient::discoverUsb()
{
    sendRequest("GET", m_baseUrl + "/api/cameras?usb_modes=true");
}
