#pragma once

#include <QHash>
#include <QJsonObject>
#include <QWidget>

class ApiClient;
class QComboBox;
class QLabel;
class QLineEdit;

class AdminPanel : public QWidget
{
public:
    explicit AdminPanel(ApiClient *client, QWidget *parent = nullptr);

private:
    void addSource();
    void editSource();
    void setupTraining();
    void setupCameras();
    void setupKeys();
    void setupModels();
    void setupBackups();

    ApiClient *m_client;
    QComboBox *m_cameras = nullptr;
    QHash<QString, QJsonObject> m_cameraRows;
    QString m_datasetId;
    QString m_datasetTarget;
};
