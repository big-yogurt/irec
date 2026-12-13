#include "MonitorPage.hpp"
#include "MonitorCanvas.hpp"
#include "ApiClient.hpp"
#include "EventLabels.hpp"
#include <QComboBox>
#include <QDateTime>
#include <QGridLayout>
#include <QLabel>
#include <QPushButton>
#include <QTimer>
#include <QVBoxLayout>

namespace
{
void thumbnail(QLabel *label, const QJsonValue &value)
{
    QPixmap image;
    if (image.loadFromData(QByteArray::fromBase64(value.toString().toLatin1()), "JPEG"))
        label->setPixmap(image.scaled(112, 112, Qt::KeepAspectRatio, Qt::FastTransformation));
    else
        label->setText("—");
}
QLabel *plain(const QString &text = {})
{
    auto *label = new QLabel(text);
    label->setTextFormat(Qt::PlainText);
    return label;
}
} // namespace

MonitorPage::MonitorPage(ApiClient *client) : m_client(client)
{
    auto *page = new QVBoxLayout(this);
    page->setContentsMargins(22, 12, 22, 14);
    page->setSpacing(12);
    auto *tools = new QHBoxLayout;
    auto *title = plain("Мониторинг");
    title->setObjectName("lead");
    tools->addWidget(title);
    m_source = new QComboBox;
    m_source->setMinimumWidth(210);
    m_source->setObjectName("monitorSource");
    tools->addWidget(m_source);
    tools->addStretch();
    m_health = plain();
    tools->addWidget(m_health);
    tools->addSpacing(12);
    m_pause = new QPushButton("Стоп-кадр");
    m_pause->setObjectName("primary");
    m_pause->setCheckable(true);
    tools->addWidget(m_pause);
    page->addLayout(tools);
    auto *body = new QHBoxLayout;
    body->setSpacing(14);
    page->addLayout(body, 1);
    auto *left = new QVBoxLayout;
    m_canvas = new MonitorCanvas;
    left->addWidget(m_canvas, 1);
    m_meta = plain();
    left->addWidget(m_meta);
    body->addLayout(left, 1);

    auto *panel = new QFrame;
    panel->setObjectName("metric");
    panel->setFixedWidth(366);
    auto *right = new QVBoxLayout(panel);
    right->setContentsMargins(16, 12, 16, 12);
    right->setSpacing(7);
    body->addWidget(panel);
    auto *options = new QHBoxLayout;
    m_mark = new QComboBox;
    m_last = new QPushButton("Восстановление");
    m_last->setCheckable(true);
    m_last->setToolTip("Показать последний ответ сервиса восстановления для этой камеры");
    options->addWidget(m_mark, 1);
    options->addWidget(m_last);
    right->addLayout(options);
    m_detailFrame = plain();
    m_status = plain();
    m_code = plain();
    m_code->setObjectName("monitorCode");
    m_code->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
    m_code->setStyleSheet("font-size:17px;font-weight:700;color:#162f46;");
    m_code->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    right->addWidget(m_detailFrame);
    right->addWidget(m_status);
    right->addWidget(m_code);
    auto *images = new QGridLayout;
    m_crop = plain();
    m_fixed = plain();
    for (auto *label : {m_crop, m_fixed})
    {
        label->setAlignment(Qt::AlignCenter);
        label->setFixedHeight(120);
        label->setStyleSheet("background:#eef3f8;border-radius:6px;");
    }
    images->addWidget(plain("До обработки"), 0, 0);
    images->addWidget(plain("После восстановления"), 0, 1);
    images->addWidget(m_crop, 1, 0);
    images->addWidget(m_fixed, 1, 1);
    images->setColumnStretch(0, 1);
    images->setColumnStretch(1, 1);
    right->addLayout(images);
    right->addSpacing(5);
    auto *timing = plain("Время по этапам");
    timing->setStyleSheet("font-weight:700;color:#203e58;");
    right->addWidget(timing);
    for (const auto *name : {"Подготовка кадра", "Детекция и уточнение", "Выравнивание", "Декодирование",
                             "Запрос восстановления", "Повторное чтение"})
    {
        auto *row = new QHBoxLayout;
        row->addWidget(plain(name));
        row->addStretch();
        auto *value = plain();
        row->addWidget(value);
        m_times << value;
        right->addLayout(row);
    }
    right->addStretch();
    m_timer = new QTimer(this);
    m_timer->setInterval(200);
    connect(m_timer, &QTimer::timeout, this, &MonitorPage::poll);
    connect(m_source, &QComboBox::activated, this, [this] {
        reset("Ожидание кадра");
        poll();
    });
    connect(m_mark, &QComboBox::activated, this, [this] {
        m_last->setChecked(false);
        details();
    });
    connect(m_last, &QPushButton::toggled, this, &MonitorPage::details);
    connect(m_pause, &QPushButton::toggled, this, [this](bool paused) {
        m_pause->setText(paused ? "Продолжить" : "Стоп-кадр");
        if (paused)
            m_health->setText("Пауза  ·  обработка продолжается");
        else
        {
            m_health->clear();
            poll();
        }
    });
    connect(client, &ApiClient::monitorFetched, this, &MonitorPage::receive);
    reset("Выберите камеру");
}

void MonitorPage::updateSources(const QJsonArray &sources)
{
    const auto previous = m_source->currentData();
    m_source->clear();
    for (const auto &entry : sources)
    {
        const auto row = entry.toObject();
        if (!row["monitor_allowed"].toBool() || !row["active"].toBool()) continue;
        const auto id = row["external_id"].toString();
        m_source->addItem(id + "   /   " + row["kind"].toString().toUpper(), id);
    }
    const int pos = m_source->findData(previous);
    if (pos >= 0)
        m_source->setCurrentIndex(pos);
    else
        reset(m_source->count() ? "Ожидание кадра" : "Нет доступных источников");
}

void MonitorPage::showEvent(QShowEvent *)
{
    m_timer->start();
    poll();
}
void MonitorPage::hideEvent(QHideEvent *)
{
    m_timer->stop();
    reset("Ожидание кадра");
}
void MonitorPage::poll()
{
    if (isVisible() && !m_pause->isChecked() && m_source->count())
        m_client->fetchMonitor(m_source->currentData().toString());
}

void MonitorPage::reset(const QString &message)
{
    m_frame = {};
    m_canvas->clear(message);
    m_mark->clear();
    m_meta->clear();
    m_health->clear();
    m_pause->setChecked(false);
    m_pause->setEnabled(false);
    m_last->setChecked(false);
    m_last->setEnabled(false);
    details();
}

void MonitorPage::receive(const QString &id, const QJsonObject &frame)
{
    if (!isVisible() || m_pause->isChecked() || id != m_source->currentData().toString()) return;
    if (!frame["available"].toBool())
    {
        reset(frame.isEmpty() ? "Поток недоступен. Проверьте связь и права доступа." : "Нет свежего кадра");
        return;
    }
    m_frame = frame;
    m_canvas->display(frame);
    m_pause->setEnabled(true);
    const auto time = QDateTime::fromMSecsSinceEpoch(frame["captured_at"].toInteger()).toString("HH:mm:ss.zzz");
    const auto fps = frame["fps"].isDouble() ? QString::number(frame["fps"].toDouble(), 'f', 1) : QString("—");
    m_meta->setText(QString("%1    ·    %2 × %3    ·    Обработка  %4 кадр/с    ·    Просмотр до 5 кадр/с")
                        .arg(time)
                        .arg(frame["width"].toInt())
                        .arg(frame["height"].toInt())
                        .arg(fps));
    const auto reason = frame["reason"].toString();
    const QString health = reason == "no_model"          ? "Нет модели"
                           : reason == "recovery_failed" ? "Ошибка восстановления"
                           : frame["mode"] == "standby"  ? "Ожидает калибровки"
                           : frame["mode"] == "hot"      ? "Горячий режим"
                                                         : "Холодный режим";
    m_health->setText(health);
    const auto marks = frame["marks"].toArray();
    const int selection = m_mark->currentIndex();
    m_mark->clear();
    for (const auto &entry : marks)
    {
        const auto mark = entry.toObject();
        m_mark->addItem(mark["corners"].isObject() ? QString("Область %1").arg(mark["slot"].toInt() + 1) : "Кадр");
    }
    if (selection >= 0 && selection < m_mark->count()) m_mark->setCurrentIndex(selection);
    m_last->setEnabled(frame["recovery"].isObject());
    if (!m_last->isEnabled()) m_last->setChecked(false);
    details();
}

void MonitorPage::details()
{
    const auto marks = m_frame["marks"].toArray();
    const int slot = m_mark->currentIndex();
    const bool last = m_last->isChecked();
    const auto mark = last                               ? m_frame["recovery"].toObject()
                      : slot >= 0 && slot < marks.size() ? marks.at(slot).toObject()
                                                         : QJsonObject();
    m_canvas->highlight(last ? -1 : slot);
    const auto state = mark["state"].toString();
    QString caption = last ? "Восстановление  ·  кадр " : "Кадр ";
    caption += QString::number(mark["index"].toInteger());
    if (mark["confidence"].isDouble())
        caption += QString("   /   %1 %").arg(mark["confidence"].toDouble() * 100, 0, 'f', 1);
    m_detailFrame->setText(mark.isEmpty() ? "Нет результатов" : caption);
    m_status->setText(state.isEmpty() ? "—" : eventLabel(state));
    const QString color = state == "decoded"                  ? "#007864"
                          : state == "decoded_after_recovery" ? "#205dc0"
                                                              : "#985313";
    m_status->setStyleSheet("font-weight:700;color:" + color);
    auto code = mark["code"].toString();
    const auto encoding = mark["encoding"].toString();
    if (encoding == "hex" || encoding == "base64") code.prepend(encoding.toUpper() + " ");
    code.replace(QChar(0x1d), QString("⟨GS⟩"));
    m_code->setText(code.isEmpty() ? "—" : code);
    m_code->setToolTip(code.toHtmlEscaped());
    thumbnail(m_crop, mark["crop"]);
    thumbnail(m_fixed, mark["restored"]);
    const auto times = mark["timings"].toObject();
    int i = 0;
    for (const auto *key : {"prepare_us", "detect_us", "rectify_us", "decode_us", "rpc_us", "reread_us"})
    {
        const auto us = times[key];
        m_times[i++]->setText(
            us.isDouble() && us.toDouble() > 0 ? QString::number(us.toDouble() / 1000, 'f', 2) + " мс" : "—");
    }
}
