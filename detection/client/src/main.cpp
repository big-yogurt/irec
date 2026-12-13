#include <QApplication>
#include <QJsonDocument>
#include <QNetworkProxy>
#include <QRegularExpression>
#include <QFile>

#include "ApiClient.hpp"
#include "LoginDialog.hpp"
#include "Workspace.hpp"
#include "MainWindow.hpp"

int main(int argc, char *argv[])
{
    QApplication app(argc, argv);
    Workspace::applyTheme(app);
    app.setApplicationName("iREC");
    app.setOrganizationName("iREC");

    ApiClient client;
    bool recoveryEnabled=false;
    if (app.arguments().contains("--local-session"))
    {
        // Only loopback ports and an ephemeral key are accepted over the launcher's pipe.
        QFile pipe;
        if (!pipe.open(stdin,QIODevice::ReadOnly)) return 2;
        const auto session = QJsonDocument::fromJson(pipe.readLine(1024)).object();
        const int api = session["api"].toInt();
        const int stream = session["stream"].toInt();
        const auto key = session["key"].toString();
        if (api<1 || api>65535 || stream<1 || stream>65535 ||
            !QRegularExpression("^[0-9A-Za-z]{64}\\z").match(key).hasMatch()) return 2;
        QNetworkProxy::setApplicationProxy(QNetworkProxy::NoProxy);
        recoveryEnabled=session["recovery"].toBool();
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(api));
        client.setLocalStreamPort(stream);
        client.setApiKey(key);
    }
    else
    {
        LoginDialog login;
        if (login.exec()!=QDialog::Accepted) return 0;
        client.setBaseUrl(login.baseUrl());
        client.setApiKey(login.apiKey());
    }
    MainWindow window;
    window.setProperty("localRecovery",recoveryEnabled);
    window.setApiClient(&client);
    window.show();
    return app.exec();
}
