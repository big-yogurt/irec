//! Модель статусов камер.
//! Отображает доступность и режимы работы (СТ-03: холодный/горячий).

#pragma once

#include <QAbstractTableModel>
#include <QJsonArray>
#include <QJsonObject>
#include <QString>
#include <QVector>

/// Строка статуса камеры.
struct CameraRow
{
    qint64 id = 0;
    QString externalId;
    QString kind;
    QString displayName;
    QString partType;
    QString calibration;
    QString mode;
    QString reason;
    int settingsVersion = 0;
    bool active = false;
};

/// Таблица камер.
class CameraStatusModel : public QAbstractTableModel
{
    Q_OBJECT

public:
    explicit CameraStatusModel(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    int columnCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation, int role = Qt::DisplayRole) const override;

    void setCameras(const QJsonArray &cameras);
    void clear();

private:
    QVector<CameraRow> m_rows;
};