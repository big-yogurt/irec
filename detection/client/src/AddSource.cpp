#include "AdminPanel.hpp"
#include "ApiClient.hpp"

#include <QComboBox>
#include <QDialog>
#include <QDialogButtonBox>
#include <QFormLayout>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QPushButton>
#include <QRegularExpression>

void AdminPanel::addSource()
{
    QDialog dialog(this);
    dialog.setWindowTitle("Подключить камеру");
    auto *fields = new QFormLayout(&dialog);
    auto *id = new QLineEdit;
    auto *name = new QLineEdit;
    auto *part = new QLineEdit;
    auto *kind = new QComboBox;
    kind->addItems({"rtsp", "gige", "usb"});
    auto *address = new QLineEdit;
    address->setMinimumWidth(310);
    auto *device = new QComboBox;
    device->setEditable(true);
    device->lineEdit()->setPlaceholderText("/dev/video0");
    auto *refresh = new QPushButton("Обновить список устройств");
    auto *size = new QComboBox;
    auto *fps = new QComboBox;
    QJsonObject modes;
    const auto refreshRates = [&modes, device, size, fps] {
        fps->clear();
        fps->addItem("Авто");
        const auto rates = modes[device->currentText()].toObject()[size->currentText()].toArray();
        for (const auto &rate : rates)
            fps->addItem(QString::number(rate.toInt()));
        fps->setEnabled(!rates.isEmpty());
    };
    const auto refreshSizes = [&modes, device, size, refreshRates] {
        size->clear();
        size->addItem("Авто");
        size->addItems(modes[device->currentText()].toObject().keys());
        size->setEnabled(size->count() > 1);
        refreshRates();
    };
    connect(size, &QComboBox::currentTextChanged, &dialog, refreshRates);
    connect(device, &QComboBox::currentTextChanged, &dialog, refreshSizes);
    refreshSizes();
    auto *hint = new QLabel;
    fields->addRow("Идентификатор", id);
    fields->addRow("Название", name);
    fields->addRow("Тип детали", part);
    fields->addRow("Протокол", kind);
    fields->addRow("Адрес", address);
    fields->addRow("Устройство сервера", device);
    fields->addRow(refresh);
    fields->addRow("Разрешение", size);
    fields->addRow("Кадров в секунду", fps);
    fields->addRow(hint);
    fields->addRow(new QLabel("После подключения подтвердите калибровку."));
    connect(m_client, &ApiClient::usbDevicesFetched, &dialog,
            [device, hint, kind, &modes, refreshSizes](const QJsonArray &nodes, const QJsonObject &available) {
                if (kind->currentText() != "usb") return;
                modes = available;
                const auto selected = device->currentText();
                device->clear();
                for (const auto &node : nodes)
                    device->addItem(node.toString());
                if (!selected.isEmpty()) device->setEditText(selected);
                refreshSizes();
                hint->setText(nodes.isEmpty() ? "Нет устройств. Подключите камеру к серверу и обновите список."
                                              : "Начните с режима «Авто». Выберите устройство видеозахвата.");
            });
    connect(refresh, &QPushButton::clicked, m_client, &ApiClient::discoverUsb);
    const auto update = [=, this](const QString &type) {
        const bool usb = type == "usb";
        fields->setRowVisible(address, !usb);
        fields->setRowVisible(device, usb);
        fields->setRowVisible(refresh, usb);
        fields->setRowVisible(size, usb);
        fields->setRowVisible(fps, usb);
        address->clear();
        address->setPlaceholderText(type == "rtsp" ? "rtsp://camera.local:554/live" : "192.168.1.20");
        hint->setText(usb              ? "Поиск устройств на сервере…"
                      : type == "rtsp" ? "Для RTSP с паролем используйте локальный файл настроек."
                                       : "Введите IPv4 камеры.");
        if (usb) m_client->discoverUsb();
    };
    connect(kind, &QComboBox::currentTextChanged, &dialog, update);
    update(kind->currentText());
    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    fields->addRow(buttons);
    connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
    QString source;
    connect(buttons, &QDialogButtonBox::accepted, &dialog, [&] {
        source = address->text().trimmed();
        if (kind->currentText() == "usb")
        {
            source = device->currentText().trimmed();
            if (!QRegularExpression("^/dev/video[0-9]+$").match(source).hasMatch())
            {
                QMessageBox::warning(&dialog, "USB", "Выберите устройство, например /dev/video0.");
                return;
            }
            QStringList options;
            if (size->currentIndex()) options << "size=" + size->currentText();
            if (fps->currentIndex()) options << "fps=" + fps->currentText();
            if (!options.isEmpty()) source += "?" + options.join("&");
        }
        if (id->text().trimmed().isEmpty() || source.isEmpty())
        {
            QMessageBox::warning(&dialog, "Камера", "Заполните идентификатор и адрес.");
            return;
        }
        dialog.accept();
    });
    if (dialog.exec() != QDialog::Accepted) return;
    const auto key = id->text().trimmed();
    const auto label = name->text().trimmed();
    m_client->createCamera(key, kind->currentText(), label.isEmpty() ? key : label, part->text().trimmed(),
                           source);
}
