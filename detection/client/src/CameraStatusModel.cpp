#include "CameraStatusModel.hpp"
#include <QBrush>
#include <QHash>

CameraStatusModel::CameraStatusModel(QObject *parent)
    : QAbstractTableModel(parent)
{
}

int CameraStatusModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid())
        return 0;
    return m_rows.size();
}

int CameraStatusModel::columnCount(const QModelIndex &) const
{
    return 6;
}

QVariant CameraStatusModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_rows.size())
        return {};

    const CameraRow &row = m_rows[index.row()];

    static const QHash<QString, QString> modes {
        {"standby", "Ожидает калибровки"}, {"degraded", "Работа ограничена"},
        {"no_source", "Нет подключённого источника"}, {"no_frame", "Нет свежего кадра"},
        {"no_model", "Ожидает публикации модели"}, {"recovery_failed", "Ошибка восстановления"},
        {"cold", "Холодный режим"}, {"hot", "Горячий режим"},
    };
    if (role == Qt::ForegroundRole && index.column() == 4 && row.mode == "degraded")
        return QBrush(QColor("#ac2925"));
    if (role == Qt::UserRole + 1) return row.active ? row.mode : QString("disabled");
    if (role == Qt::DisplayRole)
    {
        switch (index.column())
        {
        case 0: return row.externalId;
        case 1: return row.kind == "demo" ? "Демо" : row.kind == "usb" ? "USB" : row.kind == "rtsp" ? "RTSP" : "GigE";
        case 2: return row.displayName;
        case 3: return row.partType;
        case 4: return row.active ? modes.value(row.reason, modes.value(row.mode, row.mode)) : QString("Отключена");
        case 5: return QString::number(row.settingsVersion);
        }
    }
    else if (role == Qt::UserRole)
    {
        return row.id;
    }

    return {};
}

QVariant CameraStatusModel::headerData(int section, Qt::Orientation orientation, int role) const
{
    if (role != Qt::DisplayRole || orientation != Qt::Horizontal)
        return {};

    switch (section)
    {
    case 0: return "ID";
    case 1: return "Тип";
    case 2: return "Название";
    case 3: return "Тип детали";
    case 4: return "Статус";
    case 5: return "Версия настроек";
    }
    return {};
}

void CameraStatusModel::setCameras(const QJsonArray &cameras)
{
    beginResetModel();
    m_rows.clear();

    for (const QJsonValue &value : cameras)
    {
        QJsonObject obj = value.toObject();

        CameraRow row;
        row.id = obj["id"].toVariant().toLongLong();
        row.externalId = obj["external_id"].toString();
        row.kind = obj["kind"].toString();
        row.displayName = obj["display_name"].toString();
        row.partType = obj["part_type"].toString();
        row.calibration = QString::fromUtf8(QJsonDocument(obj["calibration"].toObject()).toJson());
        row.settingsVersion = obj["settings_version"].toVariant().toInt();
        row.active = obj["active"].toBool();
        row.mode = obj["mode"].toString();
        row.reason = obj["reason"].toString();

        m_rows.append(row);
    }

    endResetModel();
}

void CameraStatusModel::clear()
{
    beginResetModel();
    m_rows.clear();
    endResetModel();
}