//! HTTP-клиент API detection-service.
//! Все запросы закрыты, ключ передаётся в заголовке x-api-key.

#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QObject>
#include <QString>
#include <QVector>

#include <optional>

class QWebSocket;

/// Ответ API: статус, тело JSON или текст ошибки.
struct ApiResult
{
    int status = 0;
    QJsonObject json;
    QString error;
    QString raw;

    bool ok() const { return status >= 200 && status < 300 && error.isEmpty(); }
};

/// Клиент REST API. Базовый URL и ключ настраиваются.
class ApiClient : public QObject
{
    Q_OBJECT

public:
    explicit ApiClient(QObject *parent = nullptr);

    void setBaseUrl(const QString &url);
    void setApiKey(const QString &key);
    void setLocalStreamPort(quint16 port) { m_localStreamPort=port; }
    bool localSession() const { return m_localStreamPort!=0; }
    QString apiKey() const { return m_apiKey; }

    void fetchSession();
    void connectLive();
    void resetJournal();
    void fetchRecent(const QString &camera);

    // Журнал событий.
    void fetchEvents(int limit, int offset, const QString &camera = {},
                     qint64 from = 0, qint64 to = 0);

    // Статистика.
    void fetchStats(qint64 from = 0, qint64 to = 0);
    void fetchReport(qint64 from, qint64 to);

    // Камеры.
    void fetchCameras();
    void fetchMonitor(const QString &id);
    void discoverUsb();
    void createCamera(const QString &externalId, const QString &kind,
                      const QString &displayName, const QString &partType, const QString &address = {});
    void deactivateCamera(const QString &externalId);
    void fetchCalibrationFrame(const QString &id);
    void calibrateCamera(const QString &id, const QJsonArray &zone);
    void startBackup();
    void fetchBackup(const QString &id);

    // Пороги.
    void fetchThresholds(const QString &camera = {});
    void setThresholds(float confidence, float sharpness, int version, const QString &camera = {});

    // Ключи.
    void fetchKeys();
    void createKey(const QString &role, const QString &ownerLabel, qint64 expiresAt = 0,
                   const QStringList &cameras = {});
    void renewKey(qint64 id, qint64 expiresAt);
    void revokeKey(qint64 id);

    // Версии модели.
    void fetchModels();
    void registerModel(const QString &checksum, const QString &filePath,
                       const QString &inputShape, const QString &outputShape);
    void publishModel(qint64 id, const QString &controlImage);

    // Запросы на дообучение.
    void fetchRetrainRequests();
    void createRetrainRequest(const QVector<qint64> &eventIds, const QString &comment);

signals:
    void sessionFetched(const QString &role, bool allCameras);
    void connectionChanged(bool online);
    void thresholdsUpdated(int version, const QString &camera = {});
    void liveEvent(const QJsonObject &event);
    void localizationAlert(const QString &camera);
    void liveConnected(bool connected);
    void eventsFetched(const QJsonArray &events);
    void reportFetched(const QByteArray &csv);
    void statsFetched(const QJsonArray &rows, double recoveredFraction);
    void usbDevicesFetched(const QJsonArray &devices, const QJsonObject &modes);
    void camerasFetched(const QJsonArray &cameras);
    void monitorFetched(const QString &id, const QJsonObject &frame);
    void thresholdsFetched(float confidence, float sharpness, int version, const QString &camera = {});
    void keysFetched(const QJsonArray &keys);
    void modelsFetched(const QJsonArray &models);
    void retrainFetched(const QJsonArray &requests);
    void apiError(const QString &message);
    void calibrationFrameFetched(const QString &id, const QByteArray &image);
    void modelRegistered(qint64 id);
    void backupChanged(const QJsonObject &job);
    void operationCompleted();
    void retrainSubmitted(qint64 id);
    void keyCreated(const QString &key);

private:
    void sendRequest(const QString &method, const QString &path,
                     const QJsonObject &body = {},
                     std::optional<quint64> recentGeneration = std::nullopt);

    QNetworkAccessManager *m_manager;
    QWebSocket *m_socket;
    QString m_cursorCamera;
    qint64 m_cursor = -1;
    bool m_fetchingRecent = false;
    bool m_monitorBusy = false;
    quint64 m_recentGeneration = 0;
    QString m_baseUrl;
    quint16 m_localStreamPort=0;
    QString m_apiKey;
};