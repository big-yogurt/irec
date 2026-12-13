//! Модель статистики обработки.
//! Состояния, счётчики, процент успешных чтений.

#pragma once

#include <QAbstractTableModel>
#include <QJsonArray>
#include <QString>
#include <QVector>

/// Строка статистики.
struct StatsRow
{
    QString camera;
    QString state;
    qint64 count = 0;
    double fraction = 0;
    QString partType;
};

/// Таблица статистики.
class StatsModel : public QAbstractTableModel
{
    Q_OBJECT

public:
    explicit StatsModel(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    int columnCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation, int role = Qt::DisplayRole) const override;

    void setRows(const QJsonArray &rows);
    void clear();

private:
    QVector<StatsRow> m_rows;
};