#include "AdminPanel.hpp"
#include "ApiClient.hpp"

#include <QApplication>
#include <QBuffer>
#include <QComboBox>
#include <QCheckBox>
#include <QDialogButtonBox>
#include <QImage>
#include <QJsonDocument>
#include <QSignalSpy>
#include <QInputDialog>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QPushButton>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTest>
#include <QTimer>
#include <algorithm>

class AdminActions : public QObject
{
    Q_OBJECT

private slots:
    void adminWidgetsPerformOperations()
    {
        QImage image(8, 8, QImage::Format_RGB32);
        image.fill(Qt::white);
        QBuffer buffer;
        buffer.open(QIODevice::WriteOnly);
        QVERIFY(image.save(&buffer, "PNG"));

        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        QHash<QByteArray, QJsonObject> writes;
        connect(&server, &QTcpServer::newConnection, this, [&]
        {
            auto *socket = server.nextPendingConnection();
            connect(socket, &QTcpSocket::readyRead, this, [&, socket]
            {
                const auto request = socket->peek(socket->bytesAvailable());
                const auto end = request.indexOf("\r\n\r\n");
                if (end < 0) return;
                int length = 0;
                for (const auto &line : request.left(end).split('\n'))
                    if (line.toLower().startsWith("content-length:"))
                        length = line.mid(15).trimmed().toInt();
                if (request.size() < end + 4 + length) return;
                socket->readAll();
                const auto parts = request.split(' ');
                const auto operation = parts.value(0) + " " + parts.value(1);
                const auto body = QJsonDocument::fromJson(request.mid(end + 4, length)).object();
                QByteArray reply;
                QByteArray status = "200 OK";
                QByteArray type = "application/json";
                if (operation == "GET /api/cameras" || operation == "GET /api/cameras?usb_modes=true")
                    reply = R"({"usb_modes":{"/dev/video2":{"640x480":[30]}},"usb_devices":["/dev/video2"],"cameras":[{"display_name":"Fixture","external_id":"cam-1"}]})";
                else if (operation == "GET /api/cameras/cam-1/calibration/frame")
                {
                    type = "image/png";
                    reply = buffer.data();
                }
                else if (operation == "GET /api/keys")
                    reply = R"({"keys":[{"id":7,"prefix":"fixture","owner_label":"Fixture","revoked":false}]})";
                else if (operation == "GET /api/backups/job")
                    reply = R"({"id":"job","state":"succeeded","artifact":"fixture.tar.gz"})";
                else
                {
                    writes.insert(operation, body);
                    status = "204 No Content";
                    if (operation == "POST /api/models")
                    {
                        status = "201 Created";
                        reply = R"({"id":14})";
                    }
                    else if (operation == "POST /api/keys")
                    {
                        status = "201 Created";
                        reply = R"({"key":"issued-test-key"})";
                    }
                    else if (operation == "POST /api/backups")
                    {
                        status = "202 Accepted";
                        reply = R"({"id":"job","state":"running"})";
                    }
                }
                socket->write("HTTP/1.1 " + status + "\r\nContent-Type: " + type
                              + "\r\nContent-Length: " + QByteArray::number(reply.size())
                              + "\r\nConnection: close\r\n\r\n" + reply);
                socket->disconnectFromHost();
            });
        });

        ApiClient client;
        client.setBaseUrl(QString("http://127.0.0.1:%1").arg(server.serverPort()));
        client.setApiKey("test-auth");
        AdminPanel panel(&client);
        panel.show();

        int issuePrompts = 0;
        QTimer dialogs;
        connect(&dialogs, &QTimer::timeout, this, [&]
        {
            if (auto *message = qobject_cast<QMessageBox *>(QApplication::activeModalWidget()))
            {
                message->button(QMessageBox::Yes)->click();
            }
            else if (auto *input = qobject_cast<QInputDialog *>(QApplication::activeModalWidget()))
            {
                if (input->labelText() == "Рабочее место")
                    input->setTextValue("Fixture operator");
                else if (input->windowTitle() == "Область доступа")
                    input->setTextValue("cam-1");
                if (input->windowTitle() == "Ключ выпущен" && input->textValue() == "issued-test-key")
                    ++issuePrompts;
                input->accept();
            }
            else if (auto *source = qobject_cast<QDialog *>(QApplication::activeModalWidget());
                     source && source->windowTitle() == "Подключить камеру")
            {
                source->findChild<QLineEdit *>()->setText("usb-test");
                bool ready = false;
                for (auto *combo : source->findChildren<QComboBox *>())
                {
                    if (combo->findText("usb") >= 0) combo->setCurrentText("usb");
                    if (combo->findText("640x480") >= 0) combo->setCurrentText("640x480");
                    if (combo->findText("30") >= 0) combo->setCurrentText("30");
                    if (combo->currentText() == "/dev/video2") ready = true;
                }
                if (ready) source->findChild<QDialogButtonBox *>()->button(QDialogButtonBox::Ok)->click();
            }
            else if (auto *dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
                     dialog && dialog->windowTitle() == "Контрольный кадр")
            {
                for (auto *check : dialog->findChildren<QCheckBox *>())
                    check->setChecked(true);
                dialog->findChild<QDialogButtonBox *>()->button(QDialogButtonBox::Ok)->click();
            }
        });
        dialogs.start(20);

        auto click = [&](const QString &text)
        {
            for (auto *button : panel.findChildren<QPushButton *>())
            {
                if (button->text() == text)
                {
                    QTest::mouseClick(button, Qt::LeftButton);
                    return true;
                }
            }
            return false;
        };

        QSignalSpy cameras(&client, &ApiClient::camerasFetched);
        client.fetchCameras();
        QTRY_COMPARE(cameras.count(), 1);
        QTimer::singleShot(5000, &panel, [] {
            if (auto *d = qobject_cast<QDialog *>(QApplication::activeModalWidget());
                d && d->windowTitle() == "Подключить камеру") d->reject();
        });
        QVERIFY(click("Добавить источник"));
        QTRY_VERIFY(writes.contains("POST /api/cameras"));
        QCOMPARE(writes["POST /api/cameras"]["kind"].toString(), "usb");
        QCOMPARE(writes["POST /api/cameras"]["address"].toString(), "/dev/video2?size=640x480&fps=30");
        QVERIFY(click("Открыть контрольный кадр"));
        QTRY_VERIFY(writes.contains("POST /api/cameras/cam-1/calibration"));
        QCOMPARE(writes["POST /api/cameras/cam-1/calibration"]["zone"].toArray(), (QJsonArray{0, 0, 8, 8}));
        QVERIFY(click("Деактивировать камеру"));
        QTRY_VERIFY(writes.contains("DELETE /api/cameras/cam-1"));

        QSignalSpy keys(&client, &ApiClient::keysFetched);
        QVERIFY(click("Обновить ключи"));
        QTRY_COMPARE(keys.count(), 1);
        QVERIFY(click("Продлить выбранный ключ"));
        QTRY_VERIFY(writes.contains("PUT /api/keys/7"));
        QVERIFY(writes["PUT /api/keys/7"]["expires_at"].toInteger() > 0);
        QVERIFY(click("Отозвать выбранный ключ"));
        QTRY_VERIFY(writes.contains("DELETE /api/keys/7"));
        QVERIFY(click("Выпустить ключ"));
        QTRY_COMPARE(issuePrompts, 1);
        QCOMPARE(writes["POST /api/keys"]["owner_label"].toString(), "Fixture operator");
        QCOMPARE(writes["POST /api/keys"]["cameras"].toArray(), (QJsonArray{"cam-1"}));

        const auto fields = panel.findChildren<QLineEdit *>();
        QCOMPARE(fields.size(), 6);
        fields[0]->setText("best.onnx");
        fields[1]->setText("checksum");
        fields[2]->setText("1x3x160x160");
        fields[3]->setText("1x525x18");
        fields[5]->setText("control.png");
        QVERIFY(click("Зарегистрировать"));
        QTRY_COMPARE(fields[4]->text(), "14");
        QCOMPARE(writes["POST /api/models"]["file_path"].toString(), "best.onnx");
        QVERIFY(click("Проверить и опубликовать"));
        QTRY_VERIFY(writes.contains("POST /api/models/14/publish"));
        QCOMPARE(writes["POST /api/models/14/publish"]["control_image"].toString(), "control.png");

        QSignalSpy backup(&client, &ApiClient::backupChanged);
        QVERIFY(click("Запустить копирование"));
        QTRY_COMPARE(backup.count(), 2);
        QCOMPARE(backup.last().first().toJsonObject()["state"].toString(), "succeeded");
        const auto labels = panel.findChildren<QLabel *>();
        QVERIFY(std::any_of(labels.begin(), labels.end(), [](const QLabel *label)
        {
            return label->text() == "Архив готов: fixture.tar.gz";
        }));
    }
};

QTEST_MAIN(AdminActions)
#include "AdminActions.moc"
