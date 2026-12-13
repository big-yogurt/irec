#include "LoginDialog.hpp"

#include <QFormLayout>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QVBoxLayout>

LoginDialog::LoginDialog(QWidget *parent)
    : QDialog(parent)
    , m_keyInput(new QLineEdit(this))
    , m_urlInput(new QLineEdit(this))
    , m_loginButton(new QPushButton("Войти", this))
{
    setWindowTitle("Вход в систему технического зрения");
    setMinimumWidth(480);

    auto *mainLayout = new QVBoxLayout(this);

    mainLayout->setContentsMargins(30,26,30,26);
    mainLayout->setSpacing(18);
    auto *titleLabel = new QLabel("iREC    /    Контроль маркировки");
    titleLabel->setObjectName("lead");
    mainLayout->addWidget(titleLabel);
    mainLayout->addWidget(new QLabel("Введите ключ рабочего места для подключения к серверу."));
    m_loginButton->setObjectName("primary");
    m_loginButton->setDefault(true);
    auto *formLayout = new QFormLayout();

    m_keyInput->setPlaceholderText("API-ключ (64 символа)");
    m_keyInput->setEchoMode(QLineEdit::Password);
    formLayout->addRow("Ключ доступа", m_keyInput);

    m_urlInput->setText("https://localhost:8443");
    formLayout->addRow("Адрес сервера", m_urlInput);

    mainLayout->addLayout(formLayout);

    auto *buttonLayout = new QHBoxLayout();
    auto *cancelButton = new QPushButton("Отмена", this);
    connect(cancelButton, &QPushButton::clicked, this, &QDialog::reject);
    buttonLayout->addStretch();
    buttonLayout->addWidget(cancelButton);
    buttonLayout->addWidget(m_loginButton);
    mainLayout->addLayout(buttonLayout);

    connect(m_loginButton, &QPushButton::clicked, this, &LoginDialog::onLoginClicked);
    connect(m_keyInput, &QLineEdit::returnPressed, this, &LoginDialog::onLoginClicked);
}

void LoginDialog::onLoginClicked()
{
    if (m_keyInput->text().trimmed().isEmpty())
    {
        m_keyInput->setStyleSheet("border: 2px solid red;");
        return;
    }
    accept();
}

QString LoginDialog::apiKey() const
{
    return m_keyInput->text().trimmed();
}

QString LoginDialog::baseUrl() const
{
    return m_urlInput->text().trimmed();
}