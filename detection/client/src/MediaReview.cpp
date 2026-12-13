#include "MediaReview.hpp"
#include "ApiClient.hpp"
#include "MonitorCanvas.hpp"
#include "EventLabels.hpp"
#include <QPainter>

#include <QBuffer>
#include <QCheckBox>
#include <QDialog>
#include <QFileDialog>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QImageReader>
#include <QKeySequence>
#include <QLabel>
#include <QMessageBox>
#include <QProcess>
#include <QPushButton>
#include <QScrollArea>
#include <QShortcut>
#include <QSlider>
#include <QTimer>
#include <QVBoxLayout>

namespace
{
constexpr qint64 MaxBytes = 8 * 1024 * 1024;

QImage frameAt(const QString &path, double seconds)
{
    QProcess process;
    process.start("ffmpeg", {"-ss", QString::number(seconds, 'f', 3), "-i", path, "-frames:v", "1",
                             "-f", "image2pipe", "-vcodec", "png", "-"});
    if (!process.waitForFinished(8000) || process.exitCode() != 0)
        return {};
    QImage image;
    image.loadFromData(process.readAllStandardOutput(), "PNG");
    return image;
}

double durationOf(const QString &path)
{
    QProcess process;
    process.start("ffprobe", {"-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path});
    if (!process.waitForFinished(4000))
        return 0;
    return process.readAllStandardOutput().trimmed().toDouble();
}
} // namespace

MediaReview::MediaReview(ApiClient *client, QWidget *parent) : QDialog(parent), m_client(client)
{
    setWindowTitle("Просмотр файла");
    resize(1100, 760);
    auto *root = new QVBoxLayout(this);
    auto *tools = new QHBoxLayout;
    auto *image = new QPushButton("Открыть изображение");
    auto *video = new QPushButton("Открыть видео");
    auto *pause = new QPushButton("Пауза");
    pause->setCheckable(true);
    auto *step = new QPushButton("Кадр");
    auto *stop = new QPushButton("Стоп");
    m_recover = new QCheckBox("Запросить восстановление");
    m_recover->setToolTip("По умолчанию файл только читается. Восстановление не пишет событие в журнал.");
    tools->addWidget(image);
    tools->addWidget(video);
    tools->addWidget(pause);
    tools->addWidget(step);
    tools->addWidget(stop);
    tools->addWidget(m_recover);
    auto *oneToOne = new QPushButton("1:1");
    oneToOne->setToolTip("Исходный кадр без масштаба");
    tools->addWidget(oneToOne);
    tools->addStretch();
    root->addLayout(tools);
    m_view = new QLabel("Откройте изображение или видео с этого компьютера");
    m_view->setAlignment(Qt::AlignCenter);
    m_view->setMinimumSize(640, 420);
    m_view->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
    m_view->setObjectName("filePreview");
    auto *preview = new QScrollArea;
    preview->setAlignment(Qt::AlignCenter);
    preview->setWidget(m_view);
    m_view->adjustSize();
    root->addWidget(preview, 1);
    m_seek = new QSlider(Qt::Horizontal);
    m_seek->setEnabled(false);
    m_scale = new QSlider(Qt::Horizontal);
    m_scale->setRange(50, 200);
    m_scale->setValue(100);
    root->addWidget(m_seek);
    root->addWidget(m_scale);
    m_result = new QLabel("Файл не попадает в производственную статистику.");
    m_result->setObjectName("fileResult");
    m_result->setTextFormat(Qt::PlainText);
    m_result->setWordWrap(true);
    m_result->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
    root->addWidget(m_result);
    m_play = new QTimer(this);
    m_play->setInterval(200);
    connect(image, &QPushButton::clicked, this, &MediaReview::openImage);
    connect(video, &QPushButton::clicked, this, &MediaReview::openVideo);
    connect(oneToOne, &QPushButton::clicked, this, [this] {
        if (m_image.isNull())
            return;
        auto *dialog = new QDialog(this);
        dialog->setWindowTitle("Исходный кадр 1:1");
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        dialog->resize(720, 640);
        auto *area = new QScrollArea(dialog);
        auto *full = new QLabel;
        full->setPixmap(QPixmap::fromImage(m_image));
        full->setAlignment(Qt::AlignCenter);
        area->setWidget(full);
        area->setWidgetResizable(false);
        auto *box = new QVBoxLayout(dialog);
        box->addWidget(area);
        dialog->show();
    });
    connect(new QShortcut(QKeySequence::Open, this), &QShortcut::activated, this, &MediaReview::openImage);
    connect(new QShortcut(QKeySequence(QStringLiteral("Ctrl+Shift+O")), this), &QShortcut::activated, this,
            &MediaReview::openVideo);
    connect(new QShortcut(QKeySequence(Qt::Key_Space), this), &QShortcut::activated, pause, &QPushButton::toggle);
    connect(new QShortcut(QKeySequence(Qt::Key_Right), this), &QShortcut::activated, this, [this] {
        if (m_seek->isEnabled())
            m_seek->setValue(m_seek->value() + 1);
    });
    connect(new QShortcut(QKeySequence(Qt::Key_Escape), this), &QShortcut::activated, this, &QWidget::close);
    connect(pause, &QPushButton::toggled, this, [this](bool checked) { checked ? m_play->stop() : m_play->start(); });
    connect(step, &QPushButton::clicked, this, [this] {
        if (m_seek->isEnabled())
            m_seek->setValue(m_seek->value() + 1);
    });
    connect(stop, &QPushButton::clicked, this, [this, pause] {
        m_play->stop();
        pause->setChecked(true);
        m_generation++;
        m_waiting = false;
        m_result->setText("Остановлено. Ответ предыдущего кадра отменён.");
    });
    connect(m_seek, &QSlider::valueChanged, this, [this] { pullVideoFrame(); });
    connect(m_scale, &QSlider::valueChanged, this, [this] { applyScale(); });
    connect(m_play, &QTimer::timeout, this, [this] {
        if (m_seek->isEnabled() && m_seek->value() < m_seek->maximum())
            m_seek->setValue(m_seek->value() + 1);
    });
    connect(m_client, &ApiClient::mediaInspected, this, [this](const QJsonObject &result) {
        if (!m_waiting || result["generation"].toInteger() != m_generation)
            return;
        m_waiting = false;
        m_marks = result["marks"].toArray();
        applyScale();
        QString text = QString("Файл   ·   %1 × %2   ·   %3 мс   ·   Без записи в журнал")
                           .arg(result["width"].toInt())
                           .arg(result["height"].toInt())
                           .arg(result["duration_ms"].toInteger());
        if (m_marks.isEmpty())
            text += "\n" + eventLabel(result["state"].toString());
        for (int i = 0; i < m_marks.size(); ++i)
        {
            const auto row = m_marks.at(i).toObject();
            auto code = row["code"].toString();
            code.replace(QChar(0x1d), QString("⟨GS⟩"));
            text += QString("\nОбласть %1   ·   %2").arg(i + 1).arg(eventLabel(row["state"].toString()));
            if (!code.isEmpty()) text += "   ·   " + code;
            const auto diag = row["diagnostics"].toObject();
            if (!diag.isEmpty())
                text += QString("   ·   %1 × %2 → %3 × %4")
                            .arg(diag["input_width"].toInt())
                            .arg(diag["input_height"].toInt())
                            .arg(diag["output_width"].toInt())
                            .arg(diag["output_height"].toInt());
        }
        m_result->setText(text);
    });
    connect(m_client, &ApiClient::inspectionFailed, this, [this](qint64 generation, const QString &message) {
        if (!m_waiting || generation != m_generation)
            return;
        m_waiting = false;
        m_result->setText(message);
    });
}

void MediaReview::openImage()
{
    const auto path = QFileDialog::getOpenFileName(this, "Изображение", {}, "Изображения (*.png *.jpg *.jpeg *.bmp)");
    if (path.isEmpty())
        return;
    if (QFileInfo(path).size() > MaxBytes)
    {
        QMessageBox::warning(this, "Файл", "Изображение больше 8 МиБ.");
        return;
    }
    QImageReader reader(path);
    reader.setAutoTransform(true);
    const QImage image = reader.read();
    if (image.isNull())
    {
        QMessageBox::warning(this, "Файл", "Изображение не открывается.");
        return;
    }
    m_video.clear();
    m_seek->setEnabled(false);
    m_play->stop();
    showStill(image);
}

void MediaReview::openVideo()
{
    const auto path = QFileDialog::getOpenFileName(this, "Видео", {}, "Видео (*.mp4 *.mkv *.avi *.mov)");
    if (path.isEmpty())
        return;
    const double duration = durationOf(path);
    if (duration <= 0)
    {
        QMessageBox::warning(this, "Видео", "Не удалось прочитать длительность. Нужен ffprobe.");
        return;
    }
    m_video = path;
    m_seek->setEnabled(true);
    m_seek->setRange(0, int(duration * m_fps));
    m_seek->setValue(0);
    pullVideoFrame();
}

void MediaReview::pullVideoFrame()
{
    if (m_video.isEmpty())
        return;
    const QImage image = frameAt(m_video, m_seek->value() / m_fps);
    if (!image.isNull())
        showStill(image);
}

void MediaReview::showImage(const QImage &image)
{
    showStill(image);
}

void MediaReview::showStill(const QImage &image)
{
    m_generation = m_client->nextInspection();
    m_waiting = false;
    m_marks = {};
    m_result->setText("Идёт обработка кадра…");
    m_image = image;
    applyScale();
    request(image);
}

void MediaReview::applyScale()
{
    if (m_image.isNull())
        return;
    const double factor = m_scale->value() / 100.0;
    const QSize size(int(m_image.width() * factor), int(m_image.height() * factor));
    QPixmap pixmap(size.expandedTo(QSize(1, 1)));
    pixmap.fill(Qt::white);
    QPainter painter(&pixmap);
    painter.setRenderHint(QPainter::SmoothPixmapTransform);
    painter.drawImage(pixmap.rect(), m_image);
    MonitorCanvas::drawMarks(painter, pixmap.rect(), m_image.size(), m_marks, -1);
    painter.end();
    m_view->setPixmap(pixmap);
    m_view->resize(pixmap.size());
}

void MediaReview::request(const QImage &image)
{
    QByteArray bytes;
    QBuffer buffer(&bytes);
    if (!buffer.open(QIODevice::WriteOnly) || !image.save(&buffer, "PNG") || bytes.size() > MaxBytes)
    {
        m_result->setText("Кадр не подготовлен или больше 8 МиБ.");
        return;
    }
    m_waiting = true;
    m_client->inspectFile(bytes, m_recover->isChecked(), m_generation);
}
