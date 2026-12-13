#include "StatsModel.hpp"
#include "EventLabels.hpp"

#include <QJsonObject>

StatsModel::StatsModel(QObject *parent)
    : QAbstractTableModel(parent)
{
}

int StatsModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid())
        return 0;
    return m_rows.size();
}

int StatsModel::columnCount(const QModelIndex &) const
{
    return 5;
}

QVariant StatsModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_rows.size())
        return {};

    const StatsRow &row = m_rows[index.row()];

    if (role == Qt::UserRole + 1) return row.state;
    if (role == Qt::UserRole + 2) return row.fraction;
    if (role == Qt::DisplayRole)
    {
        switch (index.column())
        {
        case 0: return row.camera;
        case 1: return eventLabel(row.state);
        case 2: return row.count;
        case 3: return QString::number(row.fraction * 100, 'f', 2) + " %";
        case 4: return row.partType;
        }
    }

    return {};
}

QVariant StatsModel::headerData(int section, Qt::Orientation orientation, int role) const
{
    if (role != Qt::DisplayRole || orientation != Qt::Horizontal)
        return {};

    switch (section)
    {
    case 0: return "Камера";
    case 1: return "Состояние";
    case 2: return "Количество";
    case 3: return "Доля событий камеры";
    case 4: return "Тип детали";
    }
    return {};
}

void StatsModel::setRows(const QJsonArray &rows)
{
    beginResetModel();
    m_rows.clear();

    for (const QJsonValue &value : rows)
    {
        QJsonObject obj = value.toObject();

        StatsRow row;
        row.camera = obj["camera_external_id"].toString("—");
        row.state = obj["state"].toString();
        row.count = obj["count"].toVariant().toLongLong();
        row.fraction = obj["fraction"].toDouble();
        row.partType = obj["part_type"].toString("—");

        m_rows.append(row);
    }

    endResetModel();
}

void StatsModel::clear()
{
    beginResetModel();
    m_rows.clear();
    endResetModel();
}