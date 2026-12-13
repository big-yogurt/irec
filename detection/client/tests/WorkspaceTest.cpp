#include "MonitorFixture.hpp"
#include <QDoubleSpinBox>
#include "ApiClient.hpp"
#include "LoginDialog.hpp"
#include "MainWindow.hpp"
#include "Workspace.hpp"
#include <QComboBox>
#include <QDir>
#include <QLabel>
#include <QPushButton>
#include <QTabWidget>
#include <QTableView>
#include <QTcpServer>
#include <QTest>

class WorkspaceTest : public QObject
{
    Q_OBJECT
    void snapshot(QWidget &widget, const QString &name)
    {
        const auto dir = qEnvironmentVariable("IREC_SCREENSHOTS");
        if (dir.isEmpty()) return;
        QCoreApplication::processEvents();
        QVERIFY(widget.grab().save(QDir(dir).filePath(name + ".png")));
    }
  private slots:
    void initTestCase()
    {
        Workspace::applyTheme(*qApp);
        LoginDialog login;
        login.show();
        snapshot(login, "login");
    }
    void monitor()
    {
        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        MainWindow window;
        window.setApiClient(&client);
        window.show();
        client.sessionFetched("admin", true);
        auto *tabs = window.findChild<QTabWidget *>();
        int page = tabs->count() - 1;
        QVERIFY(!tabs->isTabVisible(page));
        client.camerasFetched(QJsonArray{
            QJsonObject{{"external_id", "USB-03"}, {"kind", "usb"}, {"active", true}, {"monitor_allowed", true}}});
        QVERIFY(tabs->isTabVisible(page));
        tabs->setCurrentIndex(page);
        QCoreApplication::processEvents();
        client.liveConnected(true);
        client.connectionChanged(true);
        const auto data = MonitorFixture::frame();
        client.monitorFetched("USB-03", data);
        auto *code = tabs->widget(page)->findChild<QLabel *>("monitorCode");
        QCOMPARE(code->text(), "IREC-01");
        snapshot(window, "monitor");
        auto *pause = tabs->widget(page)->findChild<QPushButton *>("primary");
        pause->click();
        client.monitorFetched("USB-03", {});
        QCOMPARE(code->text(), "IREC-01");
        pause->click();
        client.monitorFetched("other", {});
        QCOMPARE(code->text(), "IREC-01");
        client.monitorFetched("USB-03", {{"available", false}});
        QCOMPARE(code->text(), "—");
        client.monitorFetched("USB-03", data);
        tabs->setCurrentIndex(0);
        QCOMPARE(code->text(), "—");
        client.camerasFetched(QJsonArray{});
        QVERIFY(!tabs->isTabVisible(page));
    }
    void scopedThresholds()
    {
        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        MainWindow window;
        window.setApiClient(&client);
        client.sessionFetched("engineer", false);
        client.camerasFetched(QJsonArray{QJsonObject{{"external_id", "cam-1"}}});
        auto *scope = window.findChild<QComboBox *>("thresholdScope");
        QCOMPARE(scope->count(), 1);
        QCOMPARE(scope->currentData().toString(), "cam-1");
        client.thresholdsFetched(0.65f, 123, 1, "cam-1");
        client.thresholdsFetched(0.75f, 456, 2, "cam-2");
        QCOMPARE(window.findChildren<QDoubleSpinBox *>()[1]->value(), 123.);
    }
    void workspace_data()
    {
        QTest::addColumn<QString>("role");
        QTest::newRow("operator") << QString("operator");
        QTest::newRow("engineer") << QString("engineer");
        QTest::newRow("admin") << QString("admin");
    }
    void workspace()
    {
        QFETCH(QString, role);
        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        MainWindow window;
        window.setApiClient(&client);
        window.show();
        client.sessionFetched(role, true);
        auto *tabs = window.findChild<QTabWidget *>();
        QVERIFY(tabs);
        QCOMPARE(tabs->isTabVisible(2), role != "operator");
        QCOMPARE(tabs->isTabVisible(3), role != "operator");
        QCOMPARE(tabs->count(), role == "operator" ? 5 : 6);
        const QStringList cameras = {"DM-01", "DM-02", "USB-03"};
        const QStringList types = {"rtsp", "gige", "usb"};
        const QStringList names = {"Входной контроль", "Участок маркировки", "Контрольный стенд"};
        QJsonArray sources;
        for (int i = 0; i < 3; ++i)
            sources.append(QJsonObject{{"external_id", cameras[i]},
                                       {"display_name", names[i]},
                                       {"kind", types[i]},
                                       {"active", true},
                                       {"part_type", "Корпус"},
                                       {"mode", i == 0   ? "hot"
                                                : i == 1 ? "cold"
                                                         : "standby"},
                                       {"settings_version", 4}});
        client.camerasFetched(sources);
        auto *filter = window.findChild<QComboBox *>("cameraFilter");
        QCOMPARE(filter->count(), 4);
        const QStringList states = {"decoded",
                                    "decoded_after_recovery",
                                    "decoded",
                                    "blurred",
                                    "decoded",
                                    "decoded",
                                    "unreadable",
                                    "decoded",
                                    "no_candidate",
                                    "decoded",
                                    "decoded_after_recovery",
                                    "decoded"};
        QJsonArray events, stats;
        for (int i = 0; i < states.size(); ++i)
        {
            events.append(
                QJsonObject{{"id", 8052 - i},
                            {"camera_external_id", cameras[i % 3]},
                            {"captured_at", QDateTime::currentMSecsSinceEpoch() - 60000 - i * 875},
                            {"state", states[i]},
                            {"code", states[i].startsWith("decoded") ? QString("DM-2406-%1").arg(48602 - i) : "—"},
                            {"duration_ms", states[i] == "decoded_after_recovery" ? 184 : 18 + i}});
        }
        client.eventsFetched(events);
        auto *view = tabs->widget(0)->findChild<QTableView *>();
        view->selectRow(2);
        client.liveEvent(events.first().toObject());
        QCOMPARE(view->selectionModel()->selectedRows().size(), 1);
        view->clearSelection();
        client.thresholdsFetched(0.45f, 65.f, 4);
        client.connectionChanged(true);
        client.liveConnected(true);
        QCoreApplication::processEvents();
        for (auto *button : window.findChildren<QPushButton *>())
            if (button->text() == "В дообучение") QCOMPARE(button->isVisible(), role == "engineer");
        if (role == "engineer")
        {
            snapshot(window, "journal");
            tabs->setCurrentIndex(4);
            client.retrainFetched(QJsonArray{QJsonObject{{"id", 12},
                                                         {"event_ids", QJsonArray{8046, 8049}},
                                                         {"created_at", QDateTime::currentMSecsSinceEpoch()},
                                                         {"comment", "Смазанные кадры"}}});
            snapshot(window, "requests");
        }
        if (role == "admin")
        {
            const QStringList pages = {"journal", "cameras", "stats", "settings", "admin"};
            for (int i = 1; i < 5; ++i)
            {
                tabs->setCurrentIndex(i);
                if (i == 3)
                {
                    const auto fields = tabs->widget(i)->findChildren<QDoubleSpinBox *>();
                    QCOMPARE(fields.size(), 2);
                    QVERIFY(fields[1]->isVisible());
                    QCOMPARE(fields[1]->value(), 65.);
                }
                if (i == 2)
                {
                    for (const auto &camera : cameras)
                        for (int j : {0, 1, 3})
                        {
                            const int count = j == 0 ? 81 : j == 1 ? 13 : 6;
                            stats.append(QJsonObject{{"camera_external_id", camera},
                                                     {"state", states[j]},
                                                     {"count", count},
                                                     {"fraction", count / 100.0},
                                                     {"part_type", "Корпус"}});
                        }
                    client.statsFetched(stats, 13.0 / 94);
                }
                if (i == 4) window.resize(1280, 1020);
                snapshot(window, pages[i]);
            }
        }
        client.connectionChanged(false);
        QVERIFY(window.findChild<QLabel *>("warning")->isVisible());
    }
};
QTEST_MAIN(WorkspaceTest)
#include "WorkspaceTest.moc"
