#include "ApiClient.hpp"

#include <QNetworkRequest>
#include <QUrl>
#include <QUrlQuery>
#include <QWebSocket>
#include <QTimer>

ApiClient::ApiClient(QObject *parent)
    : QObject(parent)
    , m_manager(new QNetworkAccessManager(this))
    , m_socket(new QWebSocket(QString{}, QWebSocketProtocol::VersionLatest, this))
{
    connect(m_socket, &QWebSocket::connected, this, [this] { emit liveConnected(true); });
    connect(m_socket, &QWebSocket::disconnected, this, [this]
    {
        emit liveConnected(false);
        QTimer::singleShot(2000, this, &ApiClient::connectLive);
    });
    connect(m_socket, &QWebSocket::textMessageReceived, this, [this](const QString &message)
    {
        const auto notification = QJsonDocument::fromJson(message.toUtf8()).object();
        const auto event = notification["event"].toObject();
        if (notification["notification"] == "repeated_localization_failure")
            emit localizationAlert(event["camera_external_id"].toString());
        if (!event.isEmpty() && (m_cursorCamera.isEmpty()
                                 || event["camera_external_id"].toString() == m_cursorCamera))
            emit liveEvent(event);
    });
}

void ApiClient::setBaseUrl(const QString &url)
{
    m_baseUrl = url;
}

void ApiClient::setApiKey(const QString &key)
{
    m_apiKey = key;
}

void ApiClient::sendRequest(const QString &method, const QString &path,
                             const QJsonObject &body, std::optional<quint64> recentGeneration)
{
    QNetworkRequest request(QUrl{path});
    request.setTransferTimeout(5000);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
    request.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");
    if (!m_apiKey.isEmpty())
        request.setRawHeader("x-api-key", m_apiKey.toUtf8());

    QNetworkReply *reply;
    if (method == "GET")
        reply = m_manager->get(request);
    else if (method == "DELETE")
        reply = m_manager->deleteResource(request);
    else
        reply = m_manager->sendCustomRequest(request, method.toUtf8(), body.isEmpty() ? nullptr : QJsonDocument(body).toJson());

    connect(reply, &QNetworkReply::finished, this, [this, reply, method, recentGeneration, inspection = body["generation"].toInteger()]
    {
        if (recentGeneration && *recentGeneration != m_recentGeneration)
        {
            reply->deleteLater();
            return;
        }

        ApiResult result;
        result.status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const QByteArray payload = reply->readAll();


        const QUrl url = reply->request().url();
        if (url.path().startsWith("/api/cameras/") && url.path().endsWith("/monitor"))
        {
            m_monitorBusy = false;
            QJsonObject frame;
            if (result.ok() && reply->error()==QNetworkReply::NoError)
                frame=QJsonDocument::fromJson(payload).object();
            emit monitorFetched(url.path(QUrl::FullyDecoded).section('/',3,3),frame);
            reply->deleteLater();
            return;
        }
        result.raw = QString::fromUtf8(payload);
        const bool recent = recentGeneration.has_value() && !QUrlQuery(url).hasQueryItem("offset");
        if (recent)
            m_fetchingRecent = false;
        emit connectionChanged(result.status > 0 && result.status != 401 && result.status < 500);
        if (!result.ok() || reply->error() != QNetworkReply::NoError)
        {
            if (recent && result.status == 404 && m_cursor >= 0)
            {
                m_cursor = -1;
                fetchRecent(m_cursorCamera);
                reply->deleteLater();
                return;
            }
            const auto body = QJsonDocument::fromJson(result.raw.toUtf8()).object();
            result.error = body["error"].toObject()["message"].toString();
            if (result.error.isEmpty())
                result.error = reply->errorString();
            if (url.path() == "/api/inspect") emit inspectionFailed(inspection, result.error);
            else emit apiError(result.error);
            reply->deleteLater();
            return;
        }

        if (result.status == 204)
        {
            emit operationCompleted();
            reply->deleteLater();
            return;
        }

        if (url.path().endsWith("/calibration/frame"))
        {
            emit calibrationFrameFetched(url.path().section('/', 3, 3), payload);
            reply->deleteLater();
            return;
        }
        if (url.path() == "/api/report/export")
        {
            emit reportFetched(payload);
            reply->deleteLater();
            return;
        }

        QJsonParseError parseError;
        QJsonDocument doc = QJsonDocument::fromJson(result.raw.toUtf8(), &parseError);
        if (doc.isNull())
        {
            result.error = "некорректный JSON в ответе";
            if (url.path() == "/api/inspect") emit inspectionFailed(inspection, result.error);
            else emit apiError(result.error);
            reply->deleteLater();
            return;
        }

        result.json = doc.object();

        // Разбор по пути запроса.
        const QString path = url.path();
        if (path == "/api/session")
            emit sessionFetched(result.json["role"].toString(), result.json["all_cameras"].toBool());
        else if (path == "/api/events")
        {
            const auto events = result.json["events"].toArray();
            if (recent && result.json["revision"].isDouble())
            {
                const bool catchUp = QUrlQuery(url).hasQueryItem("after_revision");
                m_cursor = result.json["revision"].toInteger();
                if (catchUp && events.size() == 100)
                    QTimer::singleShot(0, this, [this, recentGeneration]
                    {
                        if (recentGeneration == m_recentGeneration)
                            fetchRecent(m_cursorCamera);
                    });
            }
            emit eventsFetched(events);
        }
        else if (path.contains("/api/stats"))
            emit statsFetched(result.json["rows"].toArray(), result.json["recovered_fraction"].toDouble(-1));
        else if (path == "/api/cameras" && method == "POST")
            emit operationCompleted();
        else if (path == "/api/cameras" && method == "GET")
        {
            if (QUrlQuery(url).hasQueryItem("usb_modes"))
                emit usbDevicesFetched(result.json["usb_devices"].toArray(),result.json["usb_modes"].toObject());
            emit camerasFetched(result.json["cameras"].toArray());
        }
        else if (path == "/api/thresholds" || (path.startsWith("/api/cameras/") && path.endsWith("/thresholds")))
        {
            const QString camera = path == "/api/thresholds" ? QString()
                : url.path(QUrl::FullyDecoded).section('/',3,3);
            if (method == "PUT")
                emit thresholdsUpdated(result.json["version"].toInt(),camera);
            else
            {
                const auto t = result.json["thresholds"].toObject();
                emit thresholdsFetched(t["confidence"].toDouble(), t["sharpness"].toDouble(),
                                       t["version"].toInt(),camera);
            }
        }
        else if (path.contains("/api/keys") && method == "GET")
            emit keysFetched(result.json["keys"].toArray());
        else if (path.contains("/api/keys") && method == "POST" && result.json.contains("key"))
            emit keyCreated(result.json["key"].toString());
        else if (path == "/api/models" && method == "GET")
            emit modelsFetched(result.json["models"].toArray());
        else if (path == "/api/models" && method == "POST")
            emit modelRegistered(result.json["id"].toInteger());
        else if (method == "PATCH" && path.startsWith("/api/cameras/"))
            emit operationCompleted();
        else if (path == "/api/training/jobs" && method == "GET")
            emit trainingJobsFetched(result.json["jobs"].toArray());
        else if (path == "/api/training/jobs" && method == "POST")
            emit trainingJobQueued(result.json["id"].toInteger());
        else if (method == "POST" && path.contains("/api/training/jobs/") && path.endsWith("/publish"))
            emit operationCompleted();
        else if (path == "/api/training/datasets" && method == "POST")
            emit trainingDatasetCreated(result.json);
        else if (path == "/api/inspect" && method == "POST")
            emit mediaInspected(result.json);
        else if (path == "/api/retrain" && method == "GET")
            emit retrainFetched(result.json["requests"].toArray());
        else if (path == "/api/retrain" && method == "POST")
            emit retrainSubmitted(result.json["id"].toInteger());
        else if (path.startsWith("/api/backups"))
            emit backupChanged(result.json);

        reply->deleteLater();
    });
}