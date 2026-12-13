#include "CameraStatusModel.hpp"
#include "EventLogModel.hpp"
#include "StatsModel.hpp"

#include <QTest>

class DisplayModels : public QObject
{
    Q_OBJECT

private slots:
    void statisticsMatchServiceFields()
    {
        StatsModel stats;
        stats.setRows({QJsonObject{{"camera_external_id", "A"}, {"part_type", "Valve"},
                                   {"state", "decoded"}, {"count", 4}, {"fraction", 0.125}}});
        QCOMPARE(stats.index(0, 0).data().toString(), "A");
        QCOMPARE(stats.index(0, 1).data().toString(), "Прочитан");
        QCOMPARE(stats.index(0, 3).data().toString(), "12.50 %");
        QCOMPARE(stats.index(0, 4).data().toString(), "Valve");
    }

    void latePendingCannotReplaceFinalResult()
    {
        EventLogModel events;
        QJsonObject pending{{"id", -135}, {"state", "recovery_pending"}};
        QJsonObject result{{"id", -135}, {"state", "decoded_after_recovery"}, {"code", "CONTROL"},
                           {"attempts", QJsonArray{QJsonObject{{"transform", "rotate90"}}}}};
        events.setEvents({pending, result, pending});
        QCOMPARE(events.rowCount(), 1);
        QCOMPARE(events.index(0, 4).data().toString(), "CONTROL");
        QVERIFY(events.index(0, 0).data(Qt::ToolTipRole).toString().contains("Поворот на 90°"));
    }

    void groupSeparatorAndRecoveryAreVisible()
    {
        EventLogModel events;
        const QString code = QString("ABC") + QChar(0x1d) + "123";
        QJsonArray attempts {QJsonObject{{"transform", "recovered_original"}}};
        events.setEvents({QJsonObject{{"id", 1}, {"code", code}, {"attempts", attempts}}});
        const auto cell = events.index(0, 4);
        QCOMPARE(cell.data().toString(), "ABC⟨GS⟩123");
        const auto details = cell.data(Qt::ToolTipRole).toString();
        QVERIFY(details.contains("После восстановления"));
        QVERIFY(details.contains("0x1D"));
    }

    void recoveryFailureIsDistinctFromMissingFrame()
    {
        CameraStatusModel cameras;
        cameras.setCameras({QJsonObject{{"mode", "degraded"}, {"active", true},
                                        {"reason", "recovery_failed"}}});
        QCOMPARE(cameras.index(0, 4).data().toString(), "Ошибка восстановления");
    }
};

QTEST_GUILESS_MAIN(DisplayModels)
#include "DisplayModels.moc"
