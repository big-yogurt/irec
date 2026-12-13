#include "MonitorPage.hpp"
#include "Workspace.hpp"
#include <QComboBox>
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
    setWindowTitle("iREC — Контроль маркировки");
    resize(1280, 720);

    buildUi();
}

void MainWindow::setApiClient(ApiClient *client)
{
    m_client = client;
    if (client->localSession())
    {
        setWindowTitle("iREC — Локальный стенд");
        const QString mode = property("localRecovery").toBool()
            ? "Детекция и восстановление" : "Только детекция";
        statusBar()->insertPermanentWidget(0,new QLabel("Локальный стенд   ·   " + mode + "   ·   Временная база"),1);
    }

    connect(m_client, &ApiClient::eventsFetched, this, [this](const QJsonArray &events)
    {
        if (m_page >= 0)
        {
            m_eventModel->clear();
            m_next->setEnabled(events.size() == 100);
            m_pageLabel->setText(QString("Страница %1 · записей %2").arg(m_page + 1).arg(events.size()));
        }
        updateJournal(events);
    });
    connect(m_client, &ApiClient::localizationAlert, this, [this](const QString &camera)
    {
        statusBar()->showMessage(QString("Повторные отказы локализации на камере %1").arg(camera), 8000);
    });
    connect(m_client, &ApiClient::liveEvent, this, [this](const QJsonObject &event)
    {
        if (m_page < 0) updateJournal(QJsonArray{event});
    });
    connect(m_client, &ApiClient::liveConnected, this, [this](bool connected)
    {
        Workspace::showStatus(m_liveStatus,connected,connected ? "●  Поток активен" : "Поток отключён · сверка по журналу");
        if (connected)
            onRefreshEvents();

    });
    connect(m_client, &ApiClient::camerasFetched, m_cameraModel, &CameraStatusModel::setCameras);
    connect(m_client, &ApiClient::camerasFetched, this, [this](const QJsonArray &rows)
    {
        const auto scope = m_scope->currentData();
        m_scope->clear();
        if (m_allCameras) m_scope->addItem("Общие пороги",QString());
        const auto selected = m_cameraFilter->currentData().toString();
        m_cameraFilter->clear();
        m_cameraFilter->addItem("Все камеры",QString());
        for (const auto &row : rows)
        {
            const auto id = row.toObject()["external_id"].toString();
            m_cameraFilter->addItem(id,id);
            m_scope->addItem(id,id);
        }
        if (scope.isValid() && m_scope->findData(scope)>=0)
            m_scope->setCurrentIndex(m_scope->findData(scope));
        else if (m_tabs->isTabVisible(m_tabs->indexOf(m_settingsTab)))
            onRefreshThresholds();
        if (m_cameraFilter->findData(selected)<0) m_cameraFilter->addItem(selected,selected);
        m_cameraFilter->setCurrentIndex(m_cameraFilter->findData(selected));
    });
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
    connect(m_client, &ApiClient::thresholdsFetched, this, [this](float confidence, float sharpness, int version, const QString &camera)
    {
        if (m_scope->currentIndex()<0 || m_scope->currentData().toString()!=camera) return;
        m_confidenceSpin->setValue(confidence);
        m_sharpnessSpin->setValue(sharpness);
        m_settingsVersion = version;
        m_thresholdVersion->setText(QString("Версия настроек: %1").arg(version));
        m_applyThresholds->setEnabled(true);
    });
    connect(m_client, &ApiClient::thresholdsUpdated, this, [this](int version, const QString &camera)
    {
        if (m_scope->currentIndex()<0 || m_scope->currentData().toString()!=camera) return;
        m_settingsVersion = version;
        m_thresholdVersion->setText(QString("Версия настроек: %1").arg(version));
        statusBar()->showMessage("Пороги сохранены", 5000);
    });
    connect(m_client, &ApiClient::connectionChanged, this, [this](bool online)
    {
        Workspace::showStatus(m_connection,online,online ? "●  Сервер доступен" : "Нет связи");
        m_warning->setVisible(!online);
    });
    connect(m_client, &ApiClient::operationCompleted, this, [this]
    {
        statusBar()->showMessage("Изменения применены", 5000);
        onRefreshCameras();
        if (m_admin)
        {
            m_client->fetchKeys();
            m_client->fetchModels();
        }
    });
    connect(m_client, &ApiClient::retrainSubmitted, this, [this](qint64 id)
    {
        statusBar()->showMessage(QString("Запрос на дообучение %1 сохранён").arg(id), 8000);
    });
    connect(m_client, &ApiClient::sessionFetched, this, [this](const QString &role, bool allCameras)
    {
        m_role->setText(role == "admin" ? "Администратор" : role == "engineer" ? "Инженер" : "Оператор");
        m_allCameras = allCameras;
        const bool mayConfigure = role == "engineer" || role == "admin";
        if (mayConfigure && allCameras) m_scope->addItem("Общие пороги",QString());
        if (role == "engineer") buildRequests();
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
            if (m_client->localSession()) m_tabs->setCurrentWidget(scroll);
            m_client->fetchModels();
            m_client->fetchKeys();
        }
        auto *monitor = new MonitorPage(m_client);
        const int index=m_tabs->addTab(monitor,"Мониторинг");
        m_tabs->setTabVisible(index,false);
        connect(m_client,&ApiClient::camerasFetched,monitor,[this,monitor,index,first=m_client->localSession()](const QJsonArray &sources) mutable {
            monitor->updateSources(sources);
            bool allowed=false;
            for (const auto &row : sources)
                allowed |= row.toObject()["monitor_allowed"].toBool();
            m_tabs->setTabVisible(index,allowed);
            if (first)
            {
                first=false;
                if (allowed) m_tabs->setCurrentIndex(index);
            }
        });
        m_client->connectLive();
        if (mayConfigure && allCameras)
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
    connect(m_tabs, &QTabWidget::currentChanged, this, [this](int) {
        if (m_tabs->currentWidget() == m_statsTab) onRefreshStats();
    });
    m_client->fetchSession();
}

void MainWindow::onRefreshEvents()
{
    if (!m_client) return;
    if (m_page < 0) m_client->fetchRecent(m_cameraFilter->currentData().toString());
}

void MainWindow::onRefreshCameras()
{
    if (!m_client) return;
    m_client->fetchCameras();
}

void MainWindow::onRefreshStats()
{
    if (!m_client) return;
    if (m_statsFrom->dateTime()>m_statsTo->dateTime())
    {
        statusBar()->showMessage("Начало периода позже окончания",5000);
        return;
    }
    m_client->fetchStats(m_statsFrom->dateTime().toMSecsSinceEpoch(),
                         m_statsTo->dateTime().toMSecsSinceEpoch());
}

void MainWindow::onRefreshThresholds()
{
    if (!m_client) return;
    m_applyThresholds->setEnabled(false);
    m_settingsVersion = 0;
    m_thresholdVersion->setText(m_scope->currentIndex()<0 ? "Нет доступных камер" : "Ожидание данных сервера");
    if (m_scope->currentIndex()>=0) m_client->fetchThresholds(m_scope->currentData().toString());
}

void MainWindow::onApplyThresholds()
{
    if (!m_client) return;
    if (m_settingsVersion < 1) return;
    m_client->setThresholds(
        static_cast<float>(m_confidenceSpin->value()),
        static_cast<float>(m_sharpnessSpin->value()),
        m_settingsVersion,m_scope->currentData().toString());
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
    m_client->fetchEvents(100, page * 100, m_cameraFilter->currentData().toString(), from, to);
}
