//! Модель журнала событий.
//! Отображает: время, камера, состояние, текст кода, длительность.

#pragma once

#include <QAbstractTableModel>
#include <QJsonArray>
#include <QJsonObject>
#include <QString>
#include <QVector>

/// Строка журнала: одно событие.
struct EventRow
{
    qint64 id = 0;
    QString camera;
    QString capturedAt;
    QString state;
    QString details;
    QString code;
    QString codeHex;
    qint64 durationMs = 0;
};

/// Таблица журнала событий.
class EventLogModel : public QAbstractTableModel
{
    Q_OBJECT

public:
    explicit EventLogModel(QObject *parent = nullptr);

    // QAbstractTableModel
    int rowCount(const QModelIndex &parent = {}) const override;
    int columnCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role = Qt::DisplayRole) const override;
    QVariant headerData(int section, Qt::Orientation orientation, int role = Qt::DisplayRole) const override;
    Qt::ItemFlags flags(const QModelIndex &index) const override;

    // Загрузка из JSON (ответ API).
    void setEvents(const QJsonArray &events);
    void setShowHex(bool enabled);
    void clear();

signals:
    void selectionChanged(qint64 eventId);

private:
    QVector<EventRow> m_rows;
    bool m_showHex = false;
};