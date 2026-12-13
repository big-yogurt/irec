#include "MainWindow.hpp"
#include "ApiClient.hpp"
#include "AdminPanel.hpp"
#include "CameraStatusModel.hpp"
#include "EventLogModel.hpp"
#include "StatsModel.hpp"

#include <QDoubleSpinBox>
#include <QDateTimeEdit>
#include <QFileDialog>
#include <QSaveFile>
#include <QLabel>
#include <QLineEdit>
#include <QScrollArea>
#include <QPushButton>
#include <QStatusBar>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>

MainWindow::MainWindow(QWidget *parent)
    : QMainWindow(parent)
{
    setWindowTitle("STZ-DM — Система технического зрения");
    resize(1280, 720);

    buildUi();
}

void MainWindow::setApiClient(ApiClient *client)
{
    m_client = client;

    connect(m_client, &ApiClient::eventsFetched, this, [this](const QJsonArray &events)
    {
        if (m_page >= 0)
        {
            m_eventModel->clear();
            m_next->setEnabled(events.size() == 100);
            m_pageLabel->setText(QString("Страница %1 · записей %2").arg(m_page + 1).arg(events.size()));
        }
        m_eventModel->setEvents(events);
    });
    connect(m_client, &ApiClient::localizationAlert, this, [this](const QString &camera)
    {
        statusBar()->showMessage(QString("Повторные отказы локализации на камере %1").arg(camera), 8000);
    });
    connect(m_client, &ApiClient::liveEvent, this, [this](const QJsonObject &event)
    {
        if (m_page < 0) m_eventModel->setEvents(QJsonArray{event});
    });
    connect(m_client, &ApiClient::liveConnected, this, [this](bool connected)
    {
        m_liveStatus->setText(connected ? "Поток подключён" : "Поток отключён · сверка по журналу");
        if (connected)
            onRefreshEvents();

    });
    connect(m_client, &ApiClient::camerasFetched, m_cameraModel, &CameraStatusModel::setCameras);
    connect(m_client, &ApiClient::reportFetched, this, [this](const QByteArray &bytes)
    {
        const auto path = QFileDialog::getSaveFileName(this, "Сохранить отчёт", "report.csv", "CSV (*.csv)");
        if (path.isEmpty()) return;
        QSaveFile file(path);
        if (!file.open(QIODevice::WriteOnly) || file.write(bytes) != bytes.size() || !file.commit())
            statusBar()->showMessage("Не удалось сохранить отчёт", 5000);
    });
    connect(m_client, &ApiClient::statsFetched, this, [this](const QJsonArray &rows, double fraction)
    {
        m_statsModel->setRows(rows);
        m_recovered->setText("Доля восстановленных среди прочитанных " +
            (fraction < 0 ? QString("—") : QString::number(fraction * 100, 'f', 2) + " %"));
    });
    connect(m_client, &ApiClient::thresholdsFetched, this, [this](float confidence, float sharpness, int version)
    {
        m_confidenceSpin->setValue(confidence);
        m_sharpnessSpin->setValue(sharpness);
        m_settingsVersion = version;
        m_thresholdVersion->setText(QString("Версия настроек: %1").arg(version));
        m_applyThresholds->setEnabled(true);
    });
    connect(m_client, &ApiClient::thresholdsUpdated, this, [this](int version)
    {
        m_settingsVersion = version;
        m_thresholdVersion->setText(QString("Версия настроек: %1").arg(version));
        statusBar()->showMessage("Пороги сохранены", 5000);
    });
    connect(m_client, &ApiClient::connectionChanged, this, [this](bool online)
    {
        m_connection->setText(online ? "Связь с сервером есть" : "Связь с сервисом потеряна");
        if (!online)
            m_connection->setText("Нет связи. Показан последний полученный журнал");
    });
    connect(m_client, &ApiClient::operationCompleted, this, [this]
    {
        statusBar()->showMessage("Изменения применены", 5000);
        onRefreshCameras();
        if (m_admin)
            m_client->fetchKeys();
    });
    connect(m_client, &ApiClient::retrainSubmitted, this, [this](qint64 id)
    {
        statusBar()->showMessage(QString("Запрос на дообучение %1 сохранён").arg(id), 8000);
    });
    connect(m_client, &ApiClient::sessionFetched, this, [this](const QString &role, bool allCameras)
    {
        const bool mayConfigure = allCameras && (role == "engineer" || role == "admin");
        m_tabs->setTabVisible(m_tabs->indexOf(m_settingsTab), mayConfigure);
        m_tabs->setTabVisible(m_tabs->indexOf(m_statsTab), role != "operator");
        m_retrain->setVisible(role == "engineer");
        if (role == "admin" && allCameras && !m_admin)
        {
            auto *scroll = new QScrollArea;
            m_admin = new AdminPanel(m_client, scroll);
            scroll->setWidget(m_admin);
            scroll->setWidgetResizable(true);
            m_tabs->addTab(scroll, "Администрирование");
            m_client->fetchKeys();
        }
        m_client->connectLive();
        if (mayConfigure)
            onRefreshThresholds();
        onRefreshEvents();
        onRefreshCameras();
        m_autoRefreshTimer->start();
    });
    connect(m_client, &ApiClient::apiError, this, [this](const QString &msg)
    {
        if (m_page >= 0 && m_pageLabel->text() == "Загрузка…")
            m_pageLabel->setText("Не удалось загрузить страницу");
        statusBar()->showMessage(msg, 5000);
    });
    m_client->fetchSession();
}

void MainWindow::onRefreshEvents()
{
    if (!m_client) return;
    if (m_page < 0) m_client->fetchRecent(m_cameraFilter->text().trimmed());
}

void MainWindow::onRefreshCameras()
{
    if (!m_client) return;
    m_client->fetchCameras();
}

void MainWindow::onRefreshStats()
{
    if (!m_client) return;
    m_client->fetchStats(m_statsFrom->dateTime().toMSecsSinceEpoch(),
                         m_statsTo->dateTime().toMSecsSinceEpoch());
}

void MainWindow::onRefreshThresholds()
{
    if (!m_client) return;
    m_client->fetchThresholds();
}

void MainWindow::onApplyThresholds()
{
    if (!m_client) return;
    if (m_settingsVersion < 1) return;
    m_client->setThresholds(
        static_cast<float>(m_confidenceSpin->value()),
        static_cast<float>(m_sharpnessSpin->value()),
        m_settingsVersion);
}

void MainWindow::onRefreshKeys()
{
    if (!m_client) return;
    m_client->fetchKeys();
}

void MainWindow::onRefreshModels()
{
    if (!m_client) return;
    m_client->fetchModels();
}

void MainWindow::loadHistory(int page)
{
    if (!m_client || page < 0) return;
    const auto from = m_journalFrom->dateTime().toMSecsSinceEpoch();
    const auto to = m_journalTo->dateTime().toMSecsSinceEpoch();
    if (from > to)
    {
        statusBar()->showMessage("Начало периода позже окончания", 5000);
        return;
    }
    m_page = page;
    m_previous->setEnabled(page > 0);
    m_next->setEnabled(false);
    m_eventModel->clear();
    m_pageLabel->setText("Загрузка…");
    m_client->fetchEvents(100, page * 100, m_cameraFilter->text().trimmed(), from, to);
}
