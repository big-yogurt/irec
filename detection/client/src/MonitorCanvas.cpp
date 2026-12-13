#include "MonitorCanvas.hpp"
#include <QPainter>
#include <QJsonObject>

MonitorCanvas::MonitorCanvas(QWidget *parent) : QWidget(parent)
{
    setMinimumSize(360, 250);
    setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
}

void MonitorCanvas::clear(const QString &text)
{
    m_image = {};
    m_marks = {};
    m_message = text;
    update();
}

void MonitorCanvas::highlight(int slot)
{
    m_slot = slot;
    update();
}

void MonitorCanvas::display(const QJsonObject &frame)
{
    m_source = {frame["width"].toInt(), frame["height"].toInt()};
    m_marks = frame["marks"].toArray();
    if (m_source.isEmpty() ||
        !m_image.loadFromData(QByteArray::fromBase64(frame["image"].toString().toLatin1()), "JPEG"))
        clear("Не удалось открыть кадр");
    update();
}

void MonitorCanvas::paintEvent(QPaintEvent *)
{
    QPainter p(this);
    p.setRenderHint(QPainter::Antialiasing);
    p.setRenderHint(QPainter::SmoothPixmapTransform);
    p.setPen(Qt::NoPen);
    p.setBrush(QColor("#102337"));
    p.drawRoundedRect(rect(), 8, 8);
    if (m_image.isNull())
    {
        p.setPen(QColor("#c1d5e6"));
        p.drawText(rect(), Qt::AlignCenter, m_message);
        return;
    }
    QRect video(QPoint(), m_source.scaled(size() - QSize(12, 12), Qt::KeepAspectRatio));
    video.moveCenter(rect().center());
    p.drawPixmap(video, m_image);
    drawMarks(p, video, m_source, m_marks, m_slot);
}

namespace
{
QPolygonF mapCorners(const QJsonObject &mark, const QRect &video, QSize source)
{
    if (source.isEmpty()) return {};
    const auto corners = mark["corners"].toObject();
    QPolygonF polygon;
    for (const auto *key : {"tl", "tr", "br", "bl"})
    {
        const auto v = corners[key].toArray();
        if (v.size() != 2 || !v.at(0).isDouble() || !v.at(1).isDouble()) return {};
        polygon << QPointF(video.x() + v.at(0).toDouble() * video.width() / source.width(),
                           video.y() + v.at(1).toDouble() * video.height() / source.height());
    }
    return polygon;
}
}

QPixmap MonitorCanvas::sourceRegion(const QJsonObject &mark) const
{
    const auto polygon = mapCorners(mark, m_image.rect(), m_source);
    if (polygon.isEmpty()) return {};
    const auto box = polygon.boundingRect().toAlignedRect();
    const int pad = qMax(box.width(), box.height()) / 10;
    const auto roi = box.adjusted(-pad, -pad, pad, pad).intersected(m_image.rect());
    return roi.isEmpty() ? QPixmap() : m_image.copy(roi);
}

void MonitorCanvas::drawMarks(QPainter &p, const QRect &video, QSize source,
                              const QJsonArray &marks, int selectedSlot)
{
    p.save();
    p.setRenderHint(QPainter::Antialiasing);
    p.setClipRect(video);
    for (int i = 0; i < marks.size(); ++i)
    {
        const auto mark = marks.at(i).toObject();
        const auto polygon = mapCorners(mark, video, source);
        if (polygon.size() != 4) continue;
        const auto state = mark["state"].toString();
        const QColor color(state == "decoded"                  ? "#35ffd2"
                           : state == "decoded_after_recovery" ? "#7ebaff"
                                                               : "#ffbc55");
        const int slot = mark["slot"].toInt(i);
        const bool selected = slot == selectedSlot;
        p.setBrush(Qt::NoBrush);
        p.setPen(QPen(QColor(0, 0, 0, 165), selected ? 5 : 3));
        p.drawPolygon(polygon);
        p.setPen(QPen(color, selected ? 3 : 1.5));
        p.drawPolygon(polygon);
        p.setBrush(color);
        if (selected)
            for (const auto &v : polygon)
                p.drawEllipse(v, 4, 4);
        const auto label = QString("#%1   %2 %").arg(slot + 1).arg(mark["confidence"].toDouble() * 100, 0, 'f', 1);
        const int w = p.fontMetrics().horizontalAdvance(label) + 20;
        const auto bounds = polygon.boundingRect();
        QRect tag(qBound(video.left(), int(bounds.left()), qMax(video.left(), video.right() - w)),
                  qMax(video.top(), int(bounds.top()) - 32), w, 25);
        p.setPen(Qt::NoPen);
        p.drawRoundedRect(tag, 4, 4);
        p.setPen(QColor("#0c2133"));
        p.drawText(tag, Qt::AlignCenter, label);
    }
    p.restore();
}
