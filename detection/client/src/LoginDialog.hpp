//! Диалог входа: ключ API вместо логина/пароля.

#pragma once

#include <QDialog>
#include <QString>

class QLineEdit;
class QPushButton;

class LoginDialog : public QDialog
{
    Q_OBJECT

public:
    explicit LoginDialog(QWidget *parent = nullptr);

    QString apiKey() const;
    QString baseUrl() const;

private slots:
    void onLoginClicked();

private:
    QLineEdit *m_keyInput;
    QLineEdit *m_urlInput;
    QPushButton *m_loginButton;
};