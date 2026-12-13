#include "ApiClient.hpp"

#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTest>
#include <QUrlQuery>

class JournalRequests : public QObject
{
    Q_OBJECT

private slots:
    void ignoresReplyFromPreviousCamera()
    {
        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        QString revision;
        QHash<QString, QTcpSocket *> requests;
        connect(&server, &QTcpServer::newConnection, this, [&]
        {
            auto *socket = server.nextPendingConnection();
            connect(socket, &QTcpSocket::readyRead, this, [&, socket]
            {
                const auto request = socket->peek(socket->bytesAvailable());
                if (request.contains("\r\n\r\n"))
                {
                    socket->readAll();
                    const auto path = request.split(' ').value(1);
                    revision = QUrlQuery(QUrl::fromEncoded(path)).queryItemValue("after_revision");
                    requests.insert(QUrlQuery(QUrl::fromEncoded(path)).queryItemValue("camera"), socket);
                }
            });
        });

        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        QSignalSpy events(&client, &ApiClient::eventsFetched);
        client.fetchRecent("first");
        QTRY_VERIFY(requests.contains("first"));
        client.fetchRecent("second");
        QTRY_VERIFY(requests.contains("second"));

        const auto respond = [&](const QString &camera, const QByteArray &id)
        {
            const QByteArray body = "{\"revision\":37,\"events\":[{\"id\":" + id + "}]}";
            auto *socket = requests.take(camera);
            socket->write("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
                          + QByteArray::number(body.size()) + "\r\nConnection: close\r\n\r\n" + body);
            socket->disconnectFromHost();
        };

        respond("second", "2");
        QTRY_COMPARE(events.count(), 1);
        QCOMPARE(events.first().first().toJsonArray().first().toObject()["id"].toInt(), 2);

        QSignalSpy disconnected(requests.value("first"), &QTcpSocket::disconnected);
        respond("first", "1");
        QTRY_COMPARE(disconnected.count(), 1);

        client.fetchRecent("second");
        QTRY_VERIFY(requests.contains("second"));
        QCOMPARE(revision, QString("37"));
        respond("second", "3");
        QTRY_COMPARE(events.count(), 2);
        QCOMPARE(events.last().first().toJsonArray().first().toObject()["id"].toInt(), 3);
    }

    void inspectFilePostsBase64WithoutPath()
    {
        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        QByteArray received;
        connect(&server, &QTcpServer::newConnection, this, [&]
        {
            auto *socket = server.nextPendingConnection();
            connect(socket, &QTcpSocket::readyRead, this, [&, socket]
            {
                received += socket->readAll();
                if (!received.contains("\r\n\r\n"))
                    return;
                const QByteArray body = "{\"persisted\":false,\"generation\":4,\"state\":\"decoded\"}";
                socket->write("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
                              + QByteArray::number(body.size()) + "\r\nConnection: close\r\n\r\n" + body);
                socket->disconnectFromHost();
            });
        });

        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        QSignalSpy inspected(&client, &ApiClient::mediaInspected);
        client.inspectFile(QByteArray::fromHex("89504e47"), false, 4);
        QTRY_COMPARE(inspected.count(), 1);
        QCOMPARE(inspected.first().first().toJsonObject()["persisted"].toBool(), false);
        QVERIFY(received.contains("POST /api/inspect"));
        QVERIFY(received.contains("image_base64"));
        QVERIFY(!received.contains("\"path\""));
        QVERIFY(received.contains("\"recover\""));
        QVERIFY(received.contains("false"));
        QVERIFY(received.contains("\"generation\""));
        QVERIFY(received.contains("4"));
    }
};

QTEST_GUILESS_MAIN(JournalRequests)
#include "JournalRequests.moc"
