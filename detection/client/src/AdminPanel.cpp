#include <QPainter>
#include <QGridLayout>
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
#include <QDoubleSpinBox>
#include <QListWidget>
#include <QSpinBox>
#include <QTimer>
#include <QVBoxLayout>

AdminPanel::AdminPanel(ApiClient *client, QWidget *parent)
    : QWidget(parent), m_client(client)
{
    auto *grid = new QGridLayout(this);
    grid->setContentsMargins(22,8,22,18);
    grid->setHorizontalSpacing(16);
    grid->setColumnStretch(0,1);
    grid->setColumnStretch(1,1);
    setupCameras();
    setupTraining();
    setupKeys();
    setupModels();
    setupBackups();
    grid->setRowStretch(2,1);
}

void AdminPanel::setupCameras()
{
    auto *group = new QGroupBox("Калибровка камеры");
    auto *form = new QFormLayout(group);
    m_cameras = new QComboBox;
    auto *showFrame = new QPushButton("Открыть контрольный кадр");
    auto *disable = new QPushButton("Деактивировать камеру");
    auto *edit = new QPushButton("Изменить адрес и темп");
    auto *add = new QPushButton("Добавить источник");
    add->setObjectName("primary");
    disable->setObjectName("danger");
    form->addRow(add);
    form->addRow(edit);
    connect(edit, &QPushButton::clicked, this, &AdminPanel::editSource);
    connect(add, &QPushButton::clicked, this, &AdminPanel::addSource);
    form->addRow("Камера", m_cameras);
    form->addRow(showFrame);
    form->addRow(disable);
    static_cast<QGridLayout *>(layout())->addWidget(group,0,0,Qt::AlignTop);

    connect(m_client, &ApiClient::camerasFetched, this, [this](const QJsonArray &cameras)
    {
        const auto selected = m_cameras->currentData();
        m_cameraRows.clear();
        m_cameras->clear();
        for (const auto &entry : cameras)
        {
            const auto camera = entry.toObject();
            const auto id = camera["external_id"].toString();
            m_cameraRows.insert(id, camera);
            m_cameras->addItem(camera["display_name"].toString(), id);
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
        auto *row = new QHBoxLayout(&dialog);
        auto *preview = new QLabel;
        const auto thumbnail = image.scaled(580,420,Qt::KeepAspectRatio,Qt::SmoothTransformation);
        row->addWidget(preview);
        auto *form = new QFormLayout;
        row->addLayout(form);
        form->addRow(new QLabel("Зона контроля  ·  " + QString::number(image.width()) +
                                " × " + QString::number(image.height()) + " пикс."));
        auto *x = new QSpinBox;
        auto *y = new QSpinBox;
        auto *width = new QSpinBox;
        auto *height = new QSpinBox;
        x->setRange(0,image.width()-1);
        y->setRange(0,image.height()-1);
        width->setRange(1,image.width());
        height->setRange(1,image.height());
        width->setValue(image.width());
        height->setValue(image.height());
        form->addRow("Левый край",x);
        form->addRow("Верхний край",y);
        form->addRow("Ширина",width);
        form->addRow("Высота",height);
        const auto outline = [=] {
            width->setMaximum(image.width()-x->value());
            height->setMaximum(image.height()-y->value());
            QPixmap marked = thumbnail;
            QPainter painter(&marked);
            painter.scale(double(marked.width())/image.width(),double(marked.height())/image.height());
            QPen pen(QColor("#00ffc9"),3);
            pen.setCosmetic(true);
            painter.setPen(pen);
            painter.drawRect(QRectF(x->value(),y->value(),width->value(),height->value()));
            painter.end();
            preview->setPixmap(marked);
        };
        for (auto *field : {x,y,width,height})
            connect(field,&QSpinBox::valueChanged,&dialog,outline);
        outline();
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
        connect(exposure, &QCheckBox::toggled, &dialog, permit);
        connect(position, &QCheckBox::toggled, &dialog, permit);
        connect(buttons, &QDialogButtonBox::accepted, &dialog, &QDialog::accept);
        connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
        if (dialog.exec() == QDialog::Accepted)
            m_client->calibrateCamera(id, {x->value(), y->value(), width->value(), height->value()});
    });
}

void AdminPanel::editSource()
{
    const auto id = m_cameras->currentData().toString();
    const auto camera = m_cameraRows.value(id);
    if (id.isEmpty() || camera.isEmpty())
        return;
    QDialog dialog(this);
    dialog.setWindowTitle("Адрес и темп");
    auto *form = new QFormLayout(&dialog);
    auto *address = new QLineEdit(camera["address"].toString());
    address->setEchoMode(camera["address"].toString().contains('@') ? QLineEdit::Password : QLineEdit::Normal);
    auto *process = new QDoubleSpinBox;
    auto *stream = new QDoubleSpinBox;
    process->setRange(0, 60);
    stream->setRange(0, 120);
    process->setSpecialValueText("без изменения");
    stream->setSpecialValueText("без изменения");
    process->setValue(camera["process_fps"].toDouble());
    stream->setValue(camera["stream_fps"].toDouble());
    form->addRow("Адрес", address);
    form->addRow("Кадров обработки в секунду", process);
    form->addRow("Кадров потока в секунду", stream);
    form->addRow(new QLabel("Пароль в адресе не показывается и не стирается, если поле оставить прежним. Смена адреса сбрасывает калибровку."));
    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    form->addRow(buttons);
    connect(buttons, &QDialogButtonBox::accepted, &dialog, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
    if (dialog.exec() != QDialog::Accepted)
        return;
    m_client->updateCamera(id, camera["revision"].toInt(1), address->text(), process->value(), stream->value());
}

void AdminPanel::setupTraining()
{
    auto *group = new QGroupBox("Обучение");
    auto *form = new QFormLayout(group);
    auto *target = new QComboBox;
    target->addItem("Детектор", "detector");
    target->addItem("Восстановление", "recovery");
    auto *mode = new QComboBox;
    mode->addItem("С нуля", "scratch");
    mode->addItem("Дообучение", "finetune");
    auto *epochs = new QComboBox;
    epochs->addItem("1", 1);
    epochs->addItem("2", 2);
    epochs->addItem("5", 5);
    auto *jobs = new QListWidget;
    auto *prepare = new QPushButton("Подготовить учебный набор");
    auto *start = new QPushButton("Запустить");
    start->setObjectName("primary");
    auto *cancel = new QPushButton("Отменить выбранное");
    auto *publish = new QPushButton("В реестр кандидатов");
    form->addRow("Модель", target);
    form->addRow("Режим", mode);
    form->addRow("Эпохи", epochs);
    form->addRow(prepare);
    form->addRow(start);
    form->addRow(jobs);
    form->addRow(cancel);
    form->addRow(publish);
    static_cast<QGridLayout *>(layout())->addWidget(group, 2, 0, 1, 2);
    connect(prepare, &QPushButton::clicked, this, [this, target] {
        m_datasetTarget = target->currentData().toString();
        m_client->createTrainingDataset(m_datasetTarget, "Проверочный набор");
    });
    connect(m_client, &ApiClient::trainingDatasetCreated, this, [this](const QJsonObject &dataset) {
        m_datasetId = dataset["id"].toString();
        QMessageBox::information(this, "Набор", QString("Примеров: %1").arg(dataset["example_count"].toInt()));
    });
    connect(start, &QPushButton::clicked, this, [this, mode, epochs, jobs] {
        if (m_datasetId.isEmpty())
        {
            QMessageBox::warning(this, "Обучение", "Сначала подготовьте набор.");
            return;
        }
        qint64 fromJob = 0;
        if (mode->currentData().toString() == "finetune")
        {
            if (const auto *item = jobs->currentItem())
                fromJob = item->data(Qt::UserRole).toLongLong();
        }
        m_client->createTrainingJob(m_datasetId, m_datasetTarget, mode->currentData().toString(),
                                    epochs->currentData().toInt(), fromJob);
    });
    connect(m_client, &ApiClient::trainingJobsFetched, this, [jobs](const QJsonArray &rows) {
        jobs->clear();
        for (const auto &row : rows)
        {
            const auto job = row.toObject();
            auto *item = new QListWidgetItem(QString("%1  %2  %3/%4  %5")
                                                 .arg(job["id"].toInteger())
                                                 .arg(job["state"].toString())
                                                 .arg(job["epoch"].toInt())
                                                 .arg(job["epochs"].toInt())
                                                 .arg(job["target"].toString()));
            item->setData(Qt::UserRole, job["id"].toInteger());
            jobs->addItem(item);
        }
    });
    connect(cancel, &QPushButton::clicked, this, [this, jobs] {
        const auto *item = jobs->currentItem();
        if (!item)
            return;
        if (QMessageBox::question(this, "Отмена", "Остановить выбранное обучение?") == QMessageBox::Yes)
            m_client->cancelTrainingJob(item->data(Qt::UserRole).toLongLong());
    });
    connect(publish, &QPushButton::clicked, this, [this, jobs] {
        const auto *item = jobs->currentItem();
        if (!item)
            return;
        if (QMessageBox::question(this, "Реестр",
                                  "Добавить готовый ONNX в кандидаты? Рабочая модель не включится сама.")
            != QMessageBox::Yes)
            return;
        m_client->publishTrainingJob(item->data(Qt::UserRole).toLongLong());
    });
    auto *timer = new QTimer(this);
    connect(timer, &QTimer::timeout, m_client, &ApiClient::fetchTrainingJobs);
    timer->start(2000);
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
    issue->setObjectName("primary");
    revoke->setObjectName("danger");
    keys->setPlaceholderText("Выберите действующий ключ");
    form->addRow(keys);
    for (auto *button : {refresh, issue, renew, revoke}) form->addRow(button);
    static_cast<QGridLayout *>(layout())->addWidget(group,0,1,Qt::AlignTop);

    connect(refresh, &QPushButton::clicked, m_client, &ApiClient::fetchKeys);
    connect(m_client, &ApiClient::keysFetched, this, [keys](const QJsonArray &entries)
    {
        const auto selected = keys->currentData();
        keys->clear();
        for (const auto &entry : entries)
        {
            const auto key = entry.toObject();
            if (!key["revoked"].toBool())
                keys->addItem(key["prefix"].toString() + "  " + key["owner_label"].toString(), key["id"].toInteger());
        }
        const int index = keys->findData(selected);
        if (index >= 0 || keys->count()==1)
            keys->setCurrentIndex(qMax(0,index));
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
    auto *versions = new QComboBox;
    versions->setPlaceholderText("Выберите зарегистрированную версию");
    auto *modelId = new QLineEdit;
    onnx->setPlaceholderText("best.onnx");
    input->setPlaceholderText("Пример  1x3x160x160");
    output->setPlaceholderText("Пример  1x525x18");
    auto *frame = new QLineEdit;
    frame->setPlaceholderText("control.png");
    auto *registerModel = new QPushButton("Зарегистрировать");
    auto *publish = new QPushButton("Проверить и опубликовать");
    form->addRow("ONNX-файл на сервере", onnx);
    form->addRow("SHA-256", checksum);
    form->addRow("Форма входа", input);
    form->addRow("Форма выхода", output);
    publish->setObjectName("primary");
    form->addRow(registerModel);
    form->addRow("Версии на сервере",versions);
    form->addRow("ID версии", modelId);
    connect(m_client,&ApiClient::modelsFetched,this,[versions,modelId](const QJsonArray &rows) {
        versions->clear();
        for (const auto &row : rows)
        {
            const auto o = row.toObject();
            const auto label = QString("№ %1   ·   %2   ·   %3").arg(o["version"].toInt())
                .arg(o["file_path"].toString(),o["published_at"].isDouble() ? "Опубликована" : "Зарегистрирована");
            versions->addItem(label,QString::number(o["id"].toInteger()));
        }
        versions->setCurrentIndex(versions->findData(modelId->text()));
    });
    connect(versions,&QComboBox::activated,this,[versions,modelId](int) {
        modelId->setText(versions->currentData().toString());
    });
    connect(modelId,&QLineEdit::textEdited,this,[versions](const QString &text) {
        versions->setCurrentIndex(versions->findData(text));
    });
    form->addRow("Контрольный кадр", frame);
    form->addRow(publish);
    static_cast<QGridLayout *>(layout())->addWidget(group,1,0,Qt::AlignTop);
    connect(registerModel, &QPushButton::clicked, this, [=, this]
    {
        m_client->registerModel(checksum->text().trimmed(), onnx->text().trimmed(),
                                input->text().trimmed(), output->text().trimmed());
    });
    connect(m_client, &ApiClient::modelRegistered, this, [this,modelId](qint64 id)
    {
        modelId->setText(QString::number(id));
        m_client->fetchModels();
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
    auto *hint = new QLabel("Создаёт архив на сервере. Состояние задания обновляется автоматически.");
    hint->setWordWrap(true);
    form->addRow(hint);
    form->addRow(start);
    form->addRow(status);
    static_cast<QGridLayout *>(layout())->addWidget(group,1,1,Qt::AlignTop);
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
