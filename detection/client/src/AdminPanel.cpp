#include "AdminPanel.hpp"
#include "ApiClient.hpp"

#include <QCheckBox>
#include <QComboBox>
#include <QDateTime>
#include <QDialog>
#include <QDialogButtonBox>
#include <QFormLayout>
#include <QGroupBox>
#include <QInputDialog>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QPixmap>
#include <QPushButton>
#include <QSpinBox>
#include <QTimer>
#include <QVBoxLayout>

AdminPanel::AdminPanel(ApiClient *client, QWidget *parent)
    : QWidget(parent), m_client(client)
{
    setLayout(new QVBoxLayout);
    setupCameras();
    setupKeys();
    setupModels();
    setupBackups();
    static_cast<QVBoxLayout *>(layout())->addStretch();
}

void AdminPanel::setupCameras()
{
    auto *group = new QGroupBox("Калибровка камеры");
    auto *form = new QFormLayout(group);
    m_cameras = new QComboBox;
    auto *showFrame = new QPushButton("Открыть контрольный кадр");
    auto *disable = new QPushButton("Деактивировать камеру");
    auto *add = new QPushButton("Добавить источник");
    form->addRow(add);
    connect(add, &QPushButton::clicked, this, [this]
    {
        QDialog dialog(this);
        dialog.setWindowTitle("Подключить камеру");
        auto *fields = new QFormLayout(&dialog);
        auto *id = new QLineEdit;
        auto *name = new QLineEdit;
        auto *part = new QLineEdit;
        auto *kind = new QComboBox;
        kind->addItems({"rtsp", "gige"});
        auto *address = new QLineEdit;
        address->setMinimumWidth(310);
        address->setPlaceholderText("rtsp://camera.local:554/live");
        connect(kind, &QComboBox::currentTextChanged, &dialog, [address](const QString &type)
        {
            address->clear();
            address->setPlaceholderText(type == "rtsp" ? "rtsp://camera.local:554/live" : "192.168.1.20");
        });
        fields->addRow("Идентификатор", id);
        fields->addRow("Название", name);
        fields->addRow("Тип детали", part);
        fields->addRow("Протокол", kind);
        fields->addRow("Адрес", address);
        fields->addRow(new QLabel("Для RTSP с паролем используйте локальный файл настроек.\nПосле подключения подтвердите калибровку."));
        auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
        fields->addRow(buttons);
        connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
        connect(buttons, &QDialogButtonBox::accepted, &dialog, [&]
        {
            if (id->text().trimmed().isEmpty() || address->text().trimmed().isEmpty())
            {
                QMessageBox::warning(&dialog, "Камера", "Заполните идентификатор и адрес.");
                return;
            }
            dialog.accept();
        });
        if (dialog.exec() != QDialog::Accepted) return;
        const auto key = id->text().trimmed();
        const auto label = name->text().trimmed();
        m_client->createCamera(key, kind->currentText(), label.isEmpty() ? key : label,
                               part->text().trimmed(), address->text().trimmed());
    });
    form->addRow("Камера", m_cameras);
    form->addRow(showFrame);
    form->addRow(disable);
    layout()->addWidget(group);

    connect(m_client, &ApiClient::camerasFetched, this, [this](const QJsonArray &cameras)
    {
        const auto selected = m_cameras->currentData();
        m_cameras->clear();
        for (const auto &entry : cameras)
        {
            const auto camera = entry.toObject();
            m_cameras->addItem(camera["display_name"].toString(), camera["external_id"].toString());
        }
        const int position = m_cameras->findData(selected);
        if (position >= 0) m_cameras->setCurrentIndex(position);
    });
    connect(showFrame, &QPushButton::clicked, this, [this]
    {
        const auto id = m_cameras->currentData().toString();
        if (!id.isEmpty()) m_client->fetchCalibrationFrame(id);
    });
    connect(disable, &QPushButton::clicked, this, [this]
    {
        const auto id = m_cameras->currentData().toString();
        if (!id.isEmpty() && QMessageBox::question(this, "Деактивация",
            QString("Остановить обработку кадров камеры %1?").arg(id)) == QMessageBox::Yes)
            m_client->deactivateCamera(id);
    });
    connect(m_client, &ApiClient::calibrationFrameFetched, this, [this](const QString &id, const QByteArray &bytes)
    {
        QPixmap image;
        if (!image.loadFromData(bytes)) return;
        QDialog dialog(this);
        dialog.setWindowTitle("Контрольный кадр");
        auto *form = new QFormLayout(&dialog);
        auto *preview = new QLabel;
        preview->setPixmap(image.scaled(640, 480, Qt::KeepAspectRatio, Qt::SmoothTransformation));
        form->addRow(preview);
        auto *x = new QSpinBox;
        auto *y = new QSpinBox;
        auto *width = new QSpinBox;
        auto *height = new QSpinBox;
        x->setRange(0, image.width() - 1);
        y->setRange(0, image.height() - 1);
        width->setRange(1, image.width());
        height->setRange(1, image.height());
        width->setValue(image.width());
        height->setValue(image.height());
        form->addRow("Левый край, пикс.", x);
        form->addRow("Верхний край, пикс.", y);
        form->addRow("Ширина, пикс.", width);
        form->addRow("Высота, пикс.", height);
        auto *exposure = new QCheckBox("Экспозиция проверена");
        auto *position = new QCheckBox("Камера установлена правильно");
        form->addRow(exposure);
        form->addRow(position);
        auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
        form->addRow(buttons);
        buttons->button(QDialogButtonBox::Ok)->setEnabled(false);
        auto permit = [=] {
            buttons->button(QDialogButtonBox::Ok)->setEnabled(exposure->isChecked() && position->isChecked());
        };
        connect(exposure, &QCheckBox::checkStateChanged, &dialog, permit);
        connect(position, &QCheckBox::checkStateChanged, &dialog, permit);
        connect(buttons, &QDialogButtonBox::accepted, &dialog, &QDialog::accept);
        connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
        if (dialog.exec() == QDialog::Accepted)
            m_client->calibrateCamera(id, {x->value(), y->value(), width->value(), height->value()});
    });
}

void AdminPanel::setupKeys()
{
    auto *group = new QGroupBox("API-ключи");
    auto *form = new QFormLayout(group);
    auto *keys = new QComboBox;
    auto *refresh = new QPushButton("Обновить ключи");
    auto *issue = new QPushButton("Выпустить ключ");
    auto *renew = new QPushButton("Продлить выбранный ключ");
    auto *revoke = new QPushButton("Отозвать выбранный ключ");
    form->addRow(keys);
    for (auto *button : {refresh, issue, renew, revoke}) form->addRow(button);
    layout()->addWidget(group);

    connect(refresh, &QPushButton::clicked, m_client, &ApiClient::fetchKeys);
    connect(m_client, &ApiClient::keysFetched, this, [keys](const QJsonArray &entries)
    {
        keys->clear();
        for (const auto &entry : entries)
        {
            const auto key = entry.toObject();
            if (!key["revoked"].toBool())
                keys->addItem(key["prefix"].toString() + "  " + key["owner_label"].toString(), key["id"].toInteger());
        }
    });
    connect(issue, &QPushButton::clicked, this, [this]
    {
        const QStringList roles = {"Оператор", "Инженер", "Администратор"};
        const auto choice = QInputDialog::getItem(this, "Выпуск ключа", "Роль", roles, 0, false);
        if (choice.isEmpty()) return;
        const QStringList values = {"operator", "engineer", "admin"};
        const auto label = QInputDialog::getText(this, "Выпуск ключа", "Рабочее место").trimmed();
        if (label.isEmpty()) return;
        bool accepted;
        const auto cameraText = QInputDialog::getText(this, "Область доступа",
            "ID камер через запятую. Пустое поле даёт доступ ко всем камерам.",
            QLineEdit::Normal, {}, &accepted);
        if (!accepted) return;
        QStringList cameras;
        for (const auto &id : cameraText.split(','))
            if (!id.trimmed().isEmpty()) cameras.append(id.trimmed());
        const int days = QInputDialog::getInt(this, "Срок ключа", "Дней", 30, 1, 3650, 1, &accepted);
        if (accepted)
            m_client->createKey(values.at(roles.indexOf(choice)), label,
                QDateTime::currentDateTimeUtc().addDays(days).toMSecsSinceEpoch(), cameras);
    });
    connect(m_client, &ApiClient::keyCreated, this, [this](const QString &key)
    {
        QInputDialog::getText(this, "Ключ выпущен", "Скопируйте ключ. Повторный показ недоступен.",
                              QLineEdit::Normal, key);
        m_client->fetchKeys();
    });
    connect(renew, &QPushButton::clicked, this, [this, keys]
    {
        if (keys->currentIndex() < 0) return;
        bool accepted;
        const int days = QInputDialog::getInt(this, "Продление ключа", "Дней от текущей даты",
                                             30, 1, 3650, 1, &accepted);
        if (accepted) m_client->renewKey(keys->currentData().toLongLong(),
            QDateTime::currentDateTimeUtc().addDays(days).toMSecsSinceEpoch());
    });
    connect(revoke, &QPushButton::clicked, this, [this, keys]
    {
        if (keys->currentIndex() >= 0 && QMessageBox::question(this, "Отзыв",
            QString("Отозвать ключ %1?").arg(keys->currentText())) == QMessageBox::Yes)
            m_client->revokeKey(keys->currentData().toLongLong());
    });
}

void AdminPanel::setupModels()
{
    auto *group = new QGroupBox("Версия модели");
    auto *form = new QFormLayout(group);
    auto *onnx = new QLineEdit;
    auto *checksum = new QLineEdit;
    auto *input = new QLineEdit;
    auto *output = new QLineEdit;
    auto *modelId = new QLineEdit;
    auto *frame = new QLineEdit;
    auto *registerModel = new QPushButton("Зарегистрировать");
    auto *publish = new QPushButton("Проверить и опубликовать");
    form->addRow("ONNX-файл на сервере", onnx);
    form->addRow("SHA-256", checksum);
    form->addRow("Форма входа", input);
    form->addRow("Форма выхода", output);
    form->addRow(registerModel);
    form->addRow("ID версии", modelId);
    form->addRow("Контрольное изображение на сервере", frame);
    form->addRow(publish);
    layout()->addWidget(group);
    connect(registerModel, &QPushButton::clicked, this, [=, this]
    {
        m_client->registerModel(checksum->text().trimmed(), onnx->text().trimmed(),
                                input->text().trimmed(), output->text().trimmed());
    });
    connect(m_client, &ApiClient::modelRegistered, this, [modelId](qint64 id)
    {
        modelId->setText(QString::number(id));
    });
    connect(publish, &QPushButton::clicked, this, [=, this]
    {
        bool valid;
        const qint64 id = modelId->text().toLongLong(&valid);
        if (valid && !frame->text().trimmed().isEmpty()) m_client->publishModel(id, frame->text().trimmed());
    });
}

void AdminPanel::setupBackups()
{
    auto *group = new QGroupBox("Резервная копия");
    auto *form = new QFormLayout(group);
    auto *start = new QPushButton("Запустить копирование");
    auto *status = new QLabel("Задание ещё не запускалось");
    form->addRow(start);
    form->addRow(status);
    layout()->addWidget(group);
    connect(start, &QPushButton::clicked, m_client, &ApiClient::startBackup);
    connect(m_client, &ApiClient::backupChanged, this, [this, status](const QJsonObject &job)
    {
        const auto state = job["state"].toString();
        if (state == "running")
        {
            status->setText("Копирование выполняется");
            const auto id = job["id"].toString();
            QTimer::singleShot(1000, this, [this, id] { m_client->fetchBackup(id); });
        }
        else if (state == "succeeded")
            status->setText(QString("Архив готов: %1").arg(job["artifact"].toString()));
        else
            status->setText(state == "interrupted" ? "Копирование прервано" : "Ошибка копирования");
    });
}
