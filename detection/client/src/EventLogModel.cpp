#include "EventLogModel.hpp"

#include <QDateTime>
#include <QBrush>
#include "EventLabels.hpp"
#include <algorithm>

EventLogModel::EventLogModel(QObject *parent)
    : QAbstractTableModel(parent)
{
}

int EventLogModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid())
        return 0;
    return m_rows.size();
}

int EventLogModel::columnCount(const QModelIndex &) const
{
    return 6;
}

QVariant EventLogModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_rows.size())
        return {};

    const EventRow &row = m_rows[index.row()];

    if (role == Qt::ToolTipRole) return row.details;

    if (role == Qt::ForegroundRole && index.column() == 3)
    {
        if (row.state == "recovery_pending") return QBrush(QColor("#6942a1"));
        if (row.state == "blurred" || row.state == "invalid_geometry" || row.state == "unreadable")
            return QBrush(QColor("#925208"));
        if (row.state == "no_candidate") return QBrush(QColor("#596579"));
        if (row.state == "decoded") return QBrush(QColor("#1a7238"));
        if (row.state == "decoded_after_recovery") return QBrush(QColor("#1e55aa"));
        if (row.state == "error" || row.state == "recovery_timeout") return QBrush(QColor("#ac2925"));
    }

    if (role == Qt::UserRole + 1) return row.state;
    if (role == Qt::DisplayRole)
    {
        switch (index.column())
        {
        case 0: return row.id;
        case 1: return row.camera;
        case 2: return row.capturedAt;
        case 3: return eventLabel(row.state);
        case 4: return m_showHex && !row.codeHex.isEmpty() ? row.codeHex : row.code;
        case 5: return row.durationMs > 0 ? QString::number(row.durationMs) + " мс" : QString("—");
        }
    }
    else if (role == Qt::UserRole)
    {
        return row.id;
    }

    return {};
}

QVariant EventLogModel::headerData(int section, Qt::Orientation orientation, int role) const
{
    if (role != Qt::DisplayRole || orientation != Qt::Horizontal)
        return {};

    switch (section)
    {
    case 0: return "ID";
    case 1: return "Камера";
    case 2: return "Время";
    case 3: return "Состояние";
    case 4: return "Код";
    case 5: return "Длительность";
    }
    return {};
}

Qt::ItemFlags EventLogModel::flags(const QModelIndex &index) const
{
    Qt::ItemFlags flags = Qt::ItemIsEnabled;
    if (index.isValid())
        flags |= Qt::ItemIsSelectable;
    return flags;
}

void EventLogModel::setEvents(const QJsonArray &events)
{
    beginResetModel();
    for (const QJsonValue &value : events)
    {
        QJsonObject obj = value.toObject();

        EventRow row;
        row.id = obj["id"].toInteger();
        row.camera = obj["camera_external_id"].toString();
        row.state = obj["state"].toString();
        row.details = QString("Событие %1 · кадр %2").arg(row.id).arg(obj["frame_index"].toInteger());
        const auto corners = obj["corners"].toObject();
        for (const QString &key : {"tl", "tr", "br", "bl"})
        {
            const auto point = corners[key].toArray();
            if (point.size() == 2)
                row.details += QString("\n%1   %2, %3").arg(key.toUpper())
                    .arg(point[0].toDouble(), 0, 'f', 1).arg(point[1].toDouble(), 0, 'f', 1);
        }
        for (const auto &value : obj["attempts"].toArray())
        {
            const auto attempt = value.toObject();
            row.details += QString("\n%1. %2 · %3 · %4 мс")
                .arg(attempt["attempt_number"].toInt()).arg(attemptLabel(attempt["transform"].toString()))
                .arg(attempt["success"].toBool() ? "прочитан" : "отказ")
                .arg(attempt["duration_ms"].toInt());
        }
        row.code = obj["code"].toString();
        row.codeHex = obj["code_hex"].toString();
        if (obj.contains("code_length"))
            row.details += QString("\nБайт: %1").arg(obj["code_length"].toInt());
        if (obj["code_encoding"] == "hex")
            row.code.prepend("HEX ");
        else if (obj["code_encoding"] == "base64")
            row.code.prepend("Base64 ");
        else if (row.code.contains(QChar(0x1d)))
        {
            row.code.replace(QChar(0x1d), QString("⟨GS⟩"));
            row.details += "\n⟨GS⟩ — разделитель полей (0x1D)";
        }
        row.durationMs = obj["duration_ms"].toVariant().toLongLong();

        // Время из unix millis в локальную строку.
        qint64 millis = obj["captured_at"].toVariant().toLongLong();
        if (millis > 0)
        {
            QDateTime dt = QDateTime::fromMSecsSinceEpoch(millis);
            row.capturedAt = dt.toString("yyyy-MM-dd HH:mm:ss.zzz");
        }

        const auto existing = std::find_if(m_rows.begin(), m_rows.end(), [&](const EventRow &entry)
        {
            return entry.id == row.id;
        });
        if (existing == m_rows.end())
            m_rows.append(row);
        else if (row.state != "recovery_pending" || existing->state == "recovery_pending")
        {
            // A delayed snapshot or live duplicate must not erase a final state or its attempts.
            if (obj.contains("attempts") || existing->state != row.state)
                *existing = row;
        }
    }

    std::sort(m_rows.begin(), m_rows.end(), [](const EventRow &a, const EventRow &b)
    {
        if (a.capturedAt != b.capturedAt) return a.capturedAt > b.capturedAt;
        return a.id > b.id;
    });
    if (m_rows.size() > 500)
        m_rows.resize(500);
    endResetModel();
}

void EventLogModel::setShowHex(bool enabled)
{
    m_showHex = enabled;
    if (!m_rows.isEmpty())
        emit dataChanged(index(0, 4), index(m_rows.size() - 1, 4));
}

void EventLogModel::clear()
{
    beginResetModel();
    m_rows.clear();
    endResetModel();
}