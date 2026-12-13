//! Точка входа приложения: логин по API-ключу, затем главное окно.

#include <QApplication>
#include <QMessageBox>
#include <QTimer>

#include "ApiClient.hpp"
#include "LoginDialog.hpp"
#include "MainWindow.hpp"

int main(int argc, char *argv[])
{
    QApplication app(argc, argv);
    app.setApplicationName("STZ-DM Client");
    app.setOrganizationName("STZ-DM");

    // Диалог входа: ключ API вместо логина/пароля.
    LoginDialog login;
    if (login.exec() != QDialog::Accepted)
        return 0;

    ApiClient client;
    client.setBaseUrl(login.baseUrl());
    client.setApiKey(login.apiKey());

    MainWindow window;
    window.setApiClient(&client);
    window.show();

    return app.exec();
}