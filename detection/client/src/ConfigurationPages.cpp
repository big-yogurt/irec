#include "MainWindow.hpp"
#include "ApiClient.hpp"
#include <QComboBox>
#include <QDateTime>
#include <QDoubleSpinBox>
#include <QFormLayout>
#include <QGroupBox>
#include <QHeaderView>
#include <QLabel>
#include <QPushButton>
#include <QTableWidget>
#include <QTabWidget>
#include <QVBoxLayout>

void MainWindow::buildThresholds()
{
    m_settingsTab = new QWidget;
    auto *page = new QHBoxLayout(m_settingsTab);
    auto *group = new QGroupBox("Пороги детекции");
    auto *form = new QFormLayout(group);
    form->setVerticalSpacing(16);
    m_scope = new QComboBox;
    m_scope->setObjectName("thresholdScope");
    m_confidenceSpin = new QDoubleSpinBox;
    m_confidenceSpin->setRange(0, 1);
    m_confidenceSpin->setSingleStep(0.05);
    m_sharpnessSpin = new QDoubleSpinBox;
    m_sharpnessSpin->setRange(0, 1000000);
    m_sharpnessSpin->setSingleStep(10);
    form->addRow("Область действия", m_scope);
    form->addRow("Уверенность детектора", m_confidenceSpin);
    form->addRow("Резкость кадра", m_sharpnessSpin);
    m_thresholdVersion = new QLabel("Ожидание данных сервера");
    form->addRow(m_thresholdVersion);
    auto *actions = new QHBoxLayout;
    auto *refresh = new QPushButton("Загрузить пороги");
    m_applyThresholds = new QPushButton("Применить");
    m_applyThresholds->setObjectName("primary");
    m_applyThresholds->setEnabled(false);
    actions->addWidget(refresh);
    actions->addWidget(m_applyThresholds);
    form->addRow(actions);
    connect(refresh, &QPushButton::clicked, this, &MainWindow::onRefreshThresholds);
    connect(m_scope, &QComboBox::activated, this, &MainWindow::onRefreshThresholds);
    connect(m_applyThresholds, &QPushButton::clicked, this, &MainWindow::onApplyThresholds);
    page->addWidget(group, 1, Qt::AlignTop);
    auto *info = new QGroupBox("Как выбрать значения");
    auto *help = new QVBoxLayout(info);
    auto *note = new QLabel("<b>Уверенность</b><p>Значение от 0 до 1. При снижении порога детектор пропускает "
                            "больше кандидатов, в том числе ложных.</p>"
                            "<b>Резкость</b><p>Минимальная дисперсия лапласиана. Кадры ниже этого порога получают "
                            "статус «Смазанный кадр».</p>"
                            "<b>Настройки камеры</b><p>Индивидуальные пороги имеют приоритет над общими. При "
                            "конфликте версий загрузите актуальные значения перед повторным изменением.</p>");
    note->setWordWrap(true);
    help->addWidget(note);
    page->addWidget(info, 1, Qt::AlignTop);
    m_tabs->setTabVisible(m_tabs->addTab(m_settingsTab, "Настройки"), false);
}

void MainWindow::buildRequests()
{
    auto *page = new QWidget;
    auto *layout = new QVBoxLayout(page);
    layout->setContentsMargins(22, 12, 22, 14);
    auto *tools = new QHBoxLayout;
    tools->addWidget(
        new QLabel("Выберите события в журнале и нажмите «В дообучение». Обучение запускается отдельно."));
    tools->addStretch();
    auto *refresh = new QPushButton("Обновить");
    tools->addWidget(refresh);
    layout->addLayout(tools);
    auto *table = new QTableWidget(0, 5);
    table->setHorizontalHeaderLabels({"Заявка", "Дата", "Состояние", "ID событий", "Комментарий"});
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setShowGrid(false);
    table->setAlternatingRowColors(true);
    table->verticalHeader()->hide();
    table->verticalHeader()->setDefaultSectionSize(42);
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
    table->horizontalHeader()->setSectionResizeMode(3, QHeaderView::Stretch);
    table->horizontalHeader()->setSectionResizeMode(4, QHeaderView::Stretch);
    layout->addWidget(table);
    auto *empty = new QLabel("Заявок пока нет");
    empty->hide();
    layout->insertWidget(1, empty);
    m_tabs->addTab(page, "Дообучение");
    connect(refresh, &QPushButton::clicked, m_client, &ApiClient::fetchRetrainRequests);
    connect(m_tabs, &QTabWidget::currentChanged, page, [this, page](int) {
        if (m_tabs->currentWidget() == page) m_client->fetchRetrainRequests();
    });
    connect(m_client, &ApiClient::retrainFetched, page, [table, empty](const QJsonArray &rows) {
        table->setRowCount(rows.size());
        empty->setVisible(rows.isEmpty());
        int i = 0;
        for (const auto &row : rows)
        {
            const auto o = row.toObject();
            QStringList ids;
            for (const auto &id : o["event_ids"].toArray())
                ids << QString::number(id.toInteger());
            const QStringList cells = {
                QString::number(o["id"].toInteger()),
                QDateTime::fromMSecsSinceEpoch(o["created_at"].toInteger()).toString("dd.MM.yyyy HH:mm"),
                o["fulfilled_at"].isDouble() ? "Выполнена" : "Зарегистрирована", ids.join(", "),
                o["comment"].toString()};
            for (int j = 0; j < cells.size(); ++j)
            {
                auto *item = new QTableWidgetItem(cells[j]);
                item->setToolTip(cells[j].toHtmlEscaped());
                table->setItem(i, j, item);
            }
            ++i;
        }
    });
}
