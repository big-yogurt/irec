#pragma once

#include <QByteArray>
#include <QDialog>
#include <QImage>
#include <QJsonArray>

class ApiClient;
class QLabel;
class QCheckBox;
class QSlider;
class QTimer;

class MediaReview : public QDialog
{
    Q_OBJECT
public:
    explicit MediaReview(ApiClient *client, QWidget *parent = nullptr);
    void showImage(const QImage &image);

private slots:
    void openImage();
    void openVideo();

private:
    void showStill(const QImage &image);
    void request(const QImage &image);
    void pullVideoFrame();
    void applyScale();
    ApiClient *m_client;
    QLabel *m_view;
    QLabel *m_result;
    QCheckBox *m_recover;
    QSlider *m_scale;
    QSlider *m_seek;
    QImage m_image;
    QJsonArray m_marks;
    QString m_video;
    QTimer *m_play;
    qint64 m_generation = 0;
    double m_fps = 25;
    bool m_waiting = false;
};
