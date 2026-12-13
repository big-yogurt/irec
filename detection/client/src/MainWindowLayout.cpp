#include "MainWindow.hpp"
#include "ApiClient.hpp"
#include "CameraStatusModel.hpp"
#include "EventLogModel.hpp"
#include "StatsModel.hpp"

#include <QDateTimeEdit>
#include <QDoubleSpinBox>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QInputDialog>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QPushButton>
#include <QStatusBar>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>
#include <QVBoxLayout>

void MainWindow::buildUi()
{
    m_eventModel = new EventLogModel(this);
    m_cameraModel = new CameraStatusModel(this);
    m_statsModel = new StatsModel(this);

    m_tabs = new QTabWidget(this);

    // --- Вкладка «Журнал» ---
    auto *journalTab = new QWidget();
    auto *journalLayout = new QVBoxLayout(journalTab);

    auto *filterLayout = new QHBoxLayout();
    m_cameraFilter = new QLineEdit();
    m_cameraFilter->setPlaceholderText("Идентификатор камеры");
    auto *refreshButton = new QPushButton("Обновить");
    connect(refreshButton, &QPushButton::clicked, this, [this]
    {
        if (m_page >= 0) loadHistory(0);
        else onRefreshEvents();
    });
    connect(m_cameraFilter, &QLineEdit::editingFinished, this, [this]
    {
        if (m_page >= 0) { loadHistory(0); return; }
        if (m_client) m_client->resetJournal();
        m_eventModel->clear();
        onRefreshEvents();
    });
    filterLayout->addWidget(m_cameraFilter);
    filterLayout->addWidget(refreshButton);
    m_retrain = new QPushButton("В дообучение");
    m_retrain->hide();
    filterLayout->addWidget(m_retrain);
    connect(m_retrain, &QPushButton::clicked, this, [this]
    {
        QVector<qint64> ids;
        for (const auto &row : m_eventView->selectionModel()->selectedRows())
            ids.append(row.data(Qt::UserRole).toLongLong());
        if (ids.isEmpty())
        {
            statusBar()->showMessage("Выберите события журнала", 5000);
            return;
        }
        bool accepted;
        const auto comment = QInputDialog::getText(this, "Запрос на дообучение", "Комментарий",
                                                   QLineEdit::Normal, {}, &accepted);
        if (accepted && m_client) m_client->createRetrainRequest(ids, comment);
    });
    journalLayout->addLayout(filterLayout);

    auto *history = new QHBoxLayout();
    const auto journalNow = QDateTime::currentDateTime();
    m_journalFrom = new QDateTimeEdit(journalNow.addDays(-1));
    m_journalTo = new QDateTimeEdit(journalNow);
    for (auto *date : {m_journalFrom, m_journalTo})
    {
        date->setCalendarPopup(true);
        date->setDisplayFormat("dd.MM.yyyy HH:mm:ss");
        history->addWidget(date);
    }
    auto *apply = new QPushButton("За период");
    auto *live = new QPushButton("К потоку");
    m_previous = new QPushButton("Назад");
    m_next = new QPushButton("Далее");
    m_previous->setEnabled(false);
    m_next->setEnabled(false);
    m_pageLabel = new QLabel("Последние события");
    history->addWidget(apply);
    history->addWidget(live);
    history->addStretch();
    history->addWidget(m_pageLabel);
    history->addWidget(m_previous);
    history->addWidget(m_next);
    journalLayout->addLayout(history);
    connect(apply, &QPushButton::clicked, this, [this] { loadHistory(0); });
    connect(m_previous, &QPushButton::clicked, this, [this] { loadHistory(m_page - 1); });
    connect(m_next, &QPushButton::clicked, this, [this] { loadHistory(m_page + 1); });
    connect(live, &QPushButton::clicked, this, [this]
    {
        m_page = -1;
        m_next->setEnabled(false);
        m_previous->setEnabled(false);
        m_pageLabel->setText("Последние события");
        if (m_client) m_client->resetJournal();
        m_eventModel->clear();
        onRefreshEvents();
    });

    m_eventView = new QTableView();
    m_eventView->setModel(m_eventModel);
    m_eventView->setSelectionBehavior(QAbstractItemView::SelectRows);
    m_eventView->setAlternatingRowColors(true);
    m_eventView->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
    connect(m_eventView, &QTableView::doubleClicked, this, [this](const QModelIndex &index)
    {
        QMessageBox details(this);
        details.setWindowTitle("Детали события");
        details.setTextFormat(Qt::PlainText);
        details.setText(index.data(Qt::ToolTipRole).toString());
        details.exec();
    });
    m_eventView->horizontalHeader()->setStretchLastSection(true);
    m_eventView->verticalHeader()->setVisible(false);
    journalLayout->addWidget(m_eventView);

    m_tabs->addTab(journalTab, "Журнал");

    // --- Вкладка «Камеры» ---
    auto *camerasTab = new QWidget();
    auto *camerasLayout = new QVBoxLayout(camerasTab);

    auto *camButtons = new QHBoxLayout();
    auto *camRefresh = new QPushButton("Обновить");
    connect(camRefresh, &QPushButton::clicked, this, &MainWindow::onRefreshCameras);
    camButtons->addStretch();
    camButtons->addWidget(camRefresh);
    camerasLayout->addLayout(camButtons);

    m_cameraView = new QTableView();
    m_cameraView->setModel(m_cameraModel);
    m_cameraView->setSelectionBehavior(QAbstractItemView::SelectRows);
    m_cameraView->horizontalHeader()->setStretchLastSection(true);
    camerasLayout->addWidget(m_cameraView);

    m_tabs->addTab(camerasTab, "Камеры");

    // --- Вкладка «Статистика» ---
    m_statsTab = new QWidget();
    auto *statsLayout = new QVBoxLayout(m_statsTab);

    auto *statsButtons = new QHBoxLayout();
    auto *statsRefresh = new QPushButton("Обновить");
    connect(statsRefresh, &QPushButton::clicked, this, &MainWindow::onRefreshStats);
    const auto now = QDateTime::currentDateTime();
    m_statsFrom = new QDateTimeEdit(now.addDays(-1), this);
    m_statsTo = new QDateTimeEdit(now, this);
    m_statsFrom->setCalendarPopup(true);
    m_statsTo->setCalendarPopup(true);
    auto *exportButton = new QPushButton("Выгрузить CSV");
    connect(exportButton, &QPushButton::clicked, this, [this]
    {
        if (m_client)
            m_client->fetchReport(m_statsFrom->dateTime().toMSecsSinceEpoch(),
                                  m_statsTo->dateTime().toMSecsSinceEpoch());
    });
    statsButtons->addWidget(new QLabel("С"));
    statsButtons->addWidget(m_statsFrom);
    statsButtons->addWidget(new QLabel("По"));
    statsButtons->addWidget(m_statsTo);
    statsButtons->addStretch();
    statsButtons->addWidget(exportButton);
    statsButtons->addWidget(statsRefresh);
    statsLayout->addLayout(statsButtons);

    m_statsView = new QTableView();
    m_statsView->setModel(m_statsModel);
    m_statsView->setSelectionBehavior(QAbstractItemView::SelectRows);
    m_statsView->horizontalHeader()->setStretchLastSection(true);
    m_recovered = new QLabel("Доля восстановленных среди прочитанных —");
    statsLayout->addWidget(m_recovered);
    statsLayout->addWidget(m_statsView);

    m_tabs->setTabVisible(m_tabs->addTab(m_statsTab, "Статистика"), false);

    // --- Вкладка «Настройки» ---
    m_settingsTab = new QWidget();
    auto *settingsLayout = new QVBoxLayout(m_settingsTab);

    // Пороги.
    auto *thresholdGroup = new QGroupBox("Пороги детекции");
    auto *thresholdLayout = new QVBoxLayout(thresholdGroup);

    auto *confLayout = new QHBoxLayout();
    confLayout->addWidget(new QLabel("Уверенность детекции:"));
    m_confidenceSpin = new QDoubleSpinBox();
    m_confidenceSpin->setRange(0.0, 1.0);
    m_confidenceSpin->setSingleStep(0.05);
    m_confidenceSpin->setDecimals(2);
    confLayout->addWidget(m_confidenceSpin);
    thresholdLayout->addLayout(confLayout);

    auto *sharpLayout = new QHBoxLayout();
    sharpLayout->addWidget(new QLabel("Порог резкости (Лапласиан):"));
    m_sharpnessSpin = new QDoubleSpinBox();
    m_sharpnessSpin->setRange(0.0, 10000.0);
    m_sharpnessSpin->setSingleStep(10.0);
    thresholdLayout->addLayout(sharpLayout);

    m_applyThresholds = new QPushButton("Применить");
    m_applyThresholds->setEnabled(false);
    connect(m_applyThresholds, &QPushButton::clicked, this, &MainWindow::onApplyThresholds);
    thresholdLayout->addWidget(m_applyThresholds);

    m_thresholdVersion = new QLabel("Версия настроек: —");
    thresholdLayout->addWidget(m_thresholdVersion);

    settingsLayout->addWidget(thresholdGroup);

    auto *refreshThresholds = new QPushButton("Загрузить пороги");
    connect(refreshThresholds, &QPushButton::clicked, this, &MainWindow::onRefreshThresholds);
    settingsLayout->addWidget(refreshThresholds);

    settingsLayout->addStretch();

    const int settingsIndex = m_tabs->addTab(m_settingsTab, "Настройки");
    m_tabs->setTabVisible(settingsIndex, false);
    m_connection = new QLabel("Проверка соединения");
    m_liveStatus = new QLabel("Ожидание потока");
    statusBar()->addPermanentWidget(m_liveStatus);
    statusBar()->addPermanentWidget(m_connection);

    setCentralWidget(m_tabs);

    // Автообновление журнала каждые 10 секунд.
    m_autoRefreshTimer = new QTimer(this);
    m_autoRefreshTimer->setInterval(10000);
    connect(m_autoRefreshTimer, &QTimer::timeout, this, [this]
    {
        onRefreshEvents();
        onRefreshCameras();
    });

}
