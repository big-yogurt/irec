#include "Workspace.hpp"
#include <QComboBox>
#include <QSignalBlocker>
#include "MainWindow.hpp"
#include "ApiClient.hpp"
#include "CameraStatusModel.hpp"
#include "EventLogModel.hpp"
#include "StatsModel.hpp"

#include <QCheckBox>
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

void MainWindow::buildJournal()
{
    // --- Вкладка «Журнал» ---
    auto *journalTab = new QWidget();
    auto *journalLayout = new QVBoxLayout(journalTab);

    journalLayout->addWidget(Workspace::summary(m_eventModel));
    auto *filterLayout = new QHBoxLayout();
    m_cameraFilter = new QComboBox();
    m_cameraFilter->setObjectName("cameraFilter");
    m_cameraFilter->addItem("Все камеры", QString());
    m_cameraFilter->setMinimumWidth(210);

    auto *hex = new QCheckBox("HEX");
    hex->setToolTip("Показать точные байты кода в шестнадцатеричном виде");
    connect(hex, &QCheckBox::toggled, m_eventModel, &EventLogModel::setShowHex);
    filterLayout->addWidget(hex);
    auto *refreshButton = new QPushButton("Обновить");
    connect(refreshButton, &QPushButton::clicked, this, [this] {
        if (m_page >= 0)
            loadHistory(0);
        else
            onRefreshEvents();
    });
    connect(m_cameraFilter, &QComboBox::activated, this, [this] {
        if (m_page >= 0)
        {
            loadHistory(0);
            return;
        }
        if (m_client) m_client->resetJournal();
        m_eventModel->clear();
        onRefreshEvents();
    });
    auto *title = new QLabel("Журнал событий");
    title->setObjectName("lead");
    filterLayout->addWidget(title);
    filterLayout->addStretch();
    filterLayout->addWidget(m_cameraFilter);
    filterLayout->addWidget(refreshButton);
    m_retrain = new QPushButton("В дообучение");
    m_retrain->hide();
    filterLayout->addWidget(m_retrain);
    connect(m_retrain, &QPushButton::clicked, this, [this] {
        QVector<qint64> ids;
        for (const auto &row : m_eventView->selectionModel()->selectedRows())
            ids.append(row.data(Qt::UserRole).toLongLong());
        if (ids.isEmpty())
        {
            statusBar()->showMessage("Выберите события журнала", 5000);
            return;
        }
        bool accepted;
        const auto comment =
            QInputDialog::getText(this, "Запрос на дообучение", "Комментарий", QLineEdit::Normal, {}, &accepted);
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
    apply->setObjectName("primary");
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
    connect(live, &QPushButton::clicked, this, [this] {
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
    connect(m_eventView, &QTableView::doubleClicked, this, [this](const QModelIndex &index) {
        QMessageBox details(this);
        details.setWindowTitle("Детали события");
        details.setTextFormat(Qt::PlainText);
        const auto cell = [index](int column) { return index.siblingAtColumn(column).data().toString(); };
        details.setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
        details.setText(cell(1) + "   ·   " + cell(2) + "\n" + cell(3) + "   /   " +
                        index.data(Qt::UserRole + 1).toString() + "\n" + cell(4) + "\n\n" +
                        index.data(Qt::ToolTipRole).toString());
        details.exec();
    });
    Workspace::table(m_eventView, 3, 4, "Событий пока нет. Проверьте камеру или выберите другой период.");
    m_eventView->verticalHeader()->setVisible(false);
    journalLayout->addWidget(m_eventView);

    m_tabs->addTab(journalTab, "Журнал");
}

void MainWindow::updateJournal(const QJsonArray &events)
{
    if (events.isEmpty()) return;
    auto *selection = m_eventView->selectionModel();
    QSet<qint64> selected;
    for (const auto &index : selection->selectedRows())
        selected.insert(index.data(Qt::UserRole).toLongLong());
    m_eventModel->setEvents(events);
    if (selected.isEmpty()) return;
    QItemSelection restored;
    for (int i = 0; i < m_eventModel->rowCount(); ++i)
    {
        const auto index = m_eventModel->index(i, 0);
        if (selected.contains(index.data(Qt::UserRole).toLongLong())) restored.select(index, index);
    }
    selection->select(restored, QItemSelectionModel::Rows | QItemSelectionModel::Select);
}
