#include "Workspace.hpp"
#include <QComboBox>
#include <QSignalBlocker>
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

    buildJournal();

    // --- Вкладка «Камеры» ---
    auto *camerasTab = new QWidget();
    auto *camerasLayout = new QVBoxLayout(camerasTab);

    auto *camButtons = new QHBoxLayout();
    auto *camRefresh = new QPushButton("Обновить");
    connect(camRefresh, &QPushButton::clicked, this, &MainWindow::onRefreshCameras);
    auto *title = new QLabel("Состояние источников");
    title->setObjectName("lead");
    camButtons->addWidget(title);
    camButtons->addStretch();
    camButtons->addWidget(camRefresh);
    camerasLayout->addLayout(camButtons);

    m_cameraView = new QTableView();
    m_cameraView->setModel(m_cameraModel);
    m_cameraView->setSelectionBehavior(QAbstractItemView::SelectRows);
    Workspace::table(m_cameraView, 4, 2, "Нет доступных камер. Проверьте подключение источников.");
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
    for (auto *date : {m_statsFrom, m_statsTo}) date->setDisplayFormat("dd.MM.yyyy HH:mm:ss");
    statsRefresh->setObjectName("primary");
    auto *exportButton = new QPushButton("Выгрузить CSV");
    connect(exportButton, &QPushButton::clicked, this, [this]
    {
        if (m_statsFrom->dateTime()>m_statsTo->dateTime())
        {
            statusBar()->showMessage("Начало периода позже окончания",5000);
            return;
        }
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
    Workspace::table(m_statsView, 1, 0, "Нет событий за выбранный период.");
    Workspace::fractionBars(m_statsView);
    m_recovered = new QLabel("Доля восстановленных среди прочитанных —");
    statsLayout->addWidget(m_recovered);
    statsLayout->addWidget(m_statsView);

    m_tabs->setTabVisible(m_tabs->addTab(m_statsTab, "Статистика"), false);

    buildThresholds();
    m_connection = new QLabel("Проверка соединения");
    m_liveStatus = new QLabel("Ожидание потока");
    auto *shell = new QWidget;
    auto *stack = new QVBoxLayout(shell);
    stack->setContentsMargins(0,0,0,0);
    stack->setSpacing(0);
    m_role = new QLabel("Вход");
    stack->addWidget(Workspace::header(m_role, m_connection, m_liveStatus));
    m_warning = new QLabel("Связь потеряна. В журнале показаны последние полученные данные.");
    m_warning->setObjectName("warning");
    m_warning->hide();
    stack->addWidget(m_warning);
    for (int i=0; i<m_tabs->count(); ++i)
    {
        auto *layout = m_tabs->widget(i)->layout();
        layout->setContentsMargins(22,12,22,14);
        layout->setSpacing(12);
    }
    stack->addWidget(m_tabs);
    setCentralWidget(shell);
    auto *detailsHint = new QLabel("Двойной щелчок по событию открывает детали   ");
    statusBar()->addPermanentWidget(detailsHint);
    connect(m_tabs,&QTabWidget::currentChanged,detailsHint,[detailsHint](int index) {
        detailsHint->setVisible(index==0);
    });




    // Автообновление журнала каждые 10 секунд.
    m_autoRefreshTimer = new QTimer(this);
    m_autoRefreshTimer->setInterval(10000);
    connect(m_autoRefreshTimer, &QTimer::timeout, this, [this]
    {
        onRefreshEvents();
        onRefreshCameras();
    });

}
