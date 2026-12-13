#include "ApiClient.hpp"
#include "MediaReview.hpp"

#include <QImage>
#include <QJsonDocument>
#include <QLabel>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTest>

class MediaReviewTest : public QObject
{
    Q_OBJECT

private slots:
    void overlaysOnlyBelongToTheirOwnFrame()
    {
        ApiClient client;
        MediaReview first(&client);
        MediaReview second(&client);
        QImage image(480, 320, QImage::Format_RGB32);
        image.fill(Qt::white);
        first.showImage(image);
        second.showImage(image);
        const auto mark = [](int x, const QString &code) {
            const QJsonObject corners{{"tl", QJsonArray{x, 60}}, {"tr", QJsonArray{x+100, 60}},
                                      {"br", QJsonArray{x+100, 160}}, {"bl", QJsonArray{x, 160}}};
            return QJsonObject{{"corners", corners}, {"code", code}, {"state", "decoded"}, {"confidence", 0.9}};
        };
        emit client.mediaInspected({{"generation", 1}, {"width", 480}, {"height", 320},
                                    {"marks", QJsonArray{mark(40, "ABC"), mark(270, "XYZ")}}});
        auto *preview = first.findChild<QLabel *>("filePreview");
        auto *text = first.findChild<QLabel *>("fileResult");
        QVERIFY(preview && text);
        QVERIFY(text->text().contains("ABC") && text->text().contains("XYZ"));
        const auto annotated = preview->pixmap().toImage();
        QVERIFY(annotated.pixelColor(40, 100) != QColor(Qt::white));
        QVERIFY(annotated.pixelColor(270, 100) != QColor(Qt::white));
        QCOMPARE(second.findChild<QLabel *>("filePreview")->pixmap().toImage().pixelColor(40, 100), QColor(Qt::white));
        first.showImage(image);
        QCOMPARE(preview->pixmap().toImage().pixelColor(40, 100), QColor(Qt::white));
        QVERIFY(!text->text().contains("ABC"));
    }

    void showImagePostsInspectWithoutDialog()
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
                const QByteArray body =
                    "{\"persisted\":false,\"camera_id\":\"file\",\"generation\":1,\"state\":\"no_candidate\"}";
                socket->write("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
                              + QByteArray::number(body.size()) + "\r\nConnection: close\r\n\r\n" + body);
                socket->disconnectFromHost();
            });
        });

        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        MediaReview dialog(&client);
        QSignalSpy inspected(&client, &ApiClient::mediaInspected);
        QImage image(16, 12, QImage::Format_Grayscale8);
        image.fill(40);
        dialog.showImage(image);
        QTRY_COMPARE(inspected.count(), 1);
        QVERIFY(received.contains("POST /api/inspect"));
        QVERIFY(received.contains("image_base64"));
        QCOMPARE(inspected.first().first().toJsonObject()["camera_id"].toString(), QString("file"));
        auto *result = dialog.findChild<QLabel *>();
        QVERIFY(result);
    }
};

QTEST_MAIN(MediaReviewTest)
#include "MediaReviewTest.moc"
