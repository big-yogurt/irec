#include "MediaReview.hpp"
#include "MonitorPage.hpp"
#include "MonitorCanvas.hpp"
#include "ApiClient.hpp"
#include "EventLabels.hpp"
#include <QComboBox>
#include <QDateTime>
#include <QDialog>
#include <QGridLayout>
#include <QKeySequence>
#include <QLabel>
#include <QPushButton>
#include <QScrollArea>
#include <QShortcut>
#include <QTimer>
#include <QVBoxLayout>

namespace
{
QPixmap preview(const QJsonValue &value)
{
    QPixmap image;
    image.loadFromData(QByteArray::fromBase64(value.toString().toLatin1()), "JPEG");
    return image;
}

void thumbnail(QLabel *label, const QPixmap &image)
{
    if (image.isNull()) label->setText("—");
    else label->setPixmap(image.scaled(210, 210, Qt::KeepAspectRatio, Qt::SmoothTransformation));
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
    auto *file = new QPushButton("Открыть изображение / видео");
    connect(file, &QPushButton::clicked, this, [this] {
        auto *dialog = new MediaReview(m_client, this);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        dialog->show();
    });
    tools->addWidget(file);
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
    panel->setMinimumWidth(460);
    panel->setMaximumWidth(620);
    auto *right = new QVBoxLayout(panel);
    right->setContentsMargins(16, 12, 16, 12);
    right->setSpacing(7);
    body->addWidget(panel);
    auto *options = new QHBoxLayout;
    m_mark = new QComboBox;
    m_last = new QPushButton("Последний ответ");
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
        label->setMinimumHeight(220);
        label->setStyleSheet("background:#eef3f8;border-radius:6px;");
    }
    m_beforeTitle = plain();
    m_afterTitle = plain();
    images->addWidget(m_beforeTitle, 0, 0);
    images->addWidget(m_afterTitle, 0, 1);
    images->addWidget(m_crop, 1, 0);
    images->addWidget(m_fixed, 1, 1);
    auto zoom = [](QWidget *parent, const QPixmap &source, const QString &title) {
        auto *dialog = new QDialog(parent);
        dialog->setWindowTitle(title);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        dialog->resize(720, 640);
        auto *area = new QScrollArea(dialog);
        auto *full = new QLabel;
        full->setPixmap(source);
        full->setAlignment(Qt::AlignCenter);
        area->setWidget(full);
        area->setWidgetResizable(false);
        auto *box = new QVBoxLayout(dialog);
        box->addWidget(area);
        dialog->show();
    };
    m_beforeZoom = new QPushButton("Увеличить");
    m_afterZoom = new QPushButton("Увеличить");
    connect(m_beforeZoom, &QPushButton::clicked, this, [this, zoom] {
        zoom(this, m_beforeImage, m_beforeTitle->text());
    });
    connect(m_afterZoom, &QPushButton::clicked, this, [this, zoom] {
        zoom(this, m_afterImage, m_afterTitle->text());
    });
    images->addWidget(m_beforeZoom, 2, 0);
    images->addWidget(m_afterZoom, 2, 1);
    auto *legend = plain("Жёлтый — кандидат. Зелёный — прочитан сразу. Синий — прочитан после восстановления.");
    legend->setWordWrap(true);
    right->addWidget(legend);
    m_diagNote = plain();
    m_diagNote->setWordWrap(true);
    m_diagNote->setObjectName("warning");
    right->addWidget(m_diagNote);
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
    connect(new QShortcut(QKeySequence(Qt::Key_Space), this), &QShortcut::activated, m_pause, &QPushButton::toggle);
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
    m_generation = -1;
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
    const auto generation = frame["generation"].toInteger();
    if (m_generation >= 0 && generation != m_generation)
    {
        m_last->setChecked(false);
        m_canvas->clear("Источник обновлён");
        m_frame = {};
    }
    m_generation = generation;
    if (!frame["available"].toBool())
    {
        reset(frame.isEmpty() ? "Поток недоступен. Проверьте связь и права доступа." : "Нет свежего кадра");
        return;
    }
    m_frame = frame;
    m_canvas->display(frame);
    m_pause->setEnabled(true);
    const auto time = QDateTime::fromMSecsSinceEpoch(frame["captured_at"].toInteger()).toString("HH:mm:ss.zzz");
    const auto rate = [](QJsonValue actual, QJsonValue requested) {
        auto label = actual.isDouble() ? QString::number(actual.toDouble(), 'f', 1) + " кадр/с" : QString("—");
        if (requested.isDouble()) label += QString(" (задано %1)").arg(requested.toDouble(), 0, 'f', 1);
        return label;
    };
    m_meta->setText(QString("%1    ·    %2 × %3    ·    Обработка %4    ·    Поток %5")
                        .arg(time)
                        .arg(frame["width"].toInt())
                        .arg(frame["height"].toInt())
                        .arg(rate(frame["fps"], frame["process_fps_requested"]))
                        .arg(rate(frame["stream_fps_actual"], frame["stream_fps_requested"])));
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
        m_mark->addItem(mark["corners"].isObject() ? QString("Область %1 из %2").arg(mark["slot"].toInt() + 1).arg(marks.size()) : "Кадр");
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
    m_canvas->highlight(last ? -1 : mark["slot"].toInt(slot));
    const auto state = mark["state"].toString();
    QString caption = last ? "Последний ответ  ·  " : "";
    const auto cameraId = m_frame["camera_id"].toString();
    caption += QString("%1  ·  кадр %2")
                   .arg(cameraId.isEmpty() ? m_source->currentData().toString() : cameraId)
                   .arg(mark["index"].toInteger());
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
    m_beforeTitle->setText(last ? "Вход восстановления" : "Участок кадра");
    m_afterTitle->setText(last ? "После восстановления" : "После гомографии");
    m_beforeImage = last ? preview(mark["crop"]) : m_canvas->sourceRegion(mark);
    m_afterImage = preview(mark[last ? "restored" : "crop"]);
    thumbnail(m_crop, m_beforeImage);
    thumbnail(m_fixed, m_afterImage);
    m_beforeZoom->setEnabled(!m_beforeImage.isNull());
    m_afterZoom->setEnabled(!m_afterImage.isNull());
    const auto diagnostics = last ? mark["diagnostics"].toObject() : QJsonObject();
    if (last && mark["index"] != m_frame["index"])
        m_diagNote->setText("Ответ относится к другому кадру. Слева показан текущий поток.");
    else if (diagnostics.isEmpty())
        m_diagNote->clear();
    else
        m_diagNote->setText(QString("%1  ·  вход %2×%3  ·  выход %4×%5  ·  предобработка %6 мс  ·  сеть %7 мс  ·  сетка %8 мс")
                                .arg(diagnostics["grid_note"].toString())
                                .arg(diagnostics["input_width"].toInt())
                                .arg(diagnostics["input_height"].toInt())
                                .arg(diagnostics["output_width"].toInt())
                                .arg(diagnostics["output_height"].toInt())
                                .arg(diagnostics["preprocess_ms"].toInteger())
                                .arg(diagnostics["inference_ms"].toInteger())
                                .arg(diagnostics["grid_ms"].toInteger()));
    m_diagNote->setVisible(!m_diagNote->text().isEmpty());
    const auto times = mark["timings"].toObject();
    int i = 0;
    for (const auto *key : {"prepare_us", "detect_us", "rectify_us", "decode_us", "rpc_us", "reread_us"})
    {
        const auto us = times[key];
        m_times[i++]->setText(
            us.isDouble() && us.toDouble() > 0 ? QString::number(us.toDouble() / 1000, 'f', 2) + " мс" : "—");
    }
}
