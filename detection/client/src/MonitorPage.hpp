#pragma once
#include <QWidget>
#include <QPixmap>
#include <QJsonObject>
class ApiClient;
class MonitorCanvas;
class QComboBox;
class QLabel;
class QTimer;
class QPushButton;

class MonitorPage final : public QWidget
{
  public:
    explicit MonitorPage(ApiClient *client);
    void updateSources(const QJsonArray &sources);

  protected:
    void showEvent(QShowEvent *) override;
    void hideEvent(QHideEvent *) override;

  private:
    void poll();
    void reset(const QString &message);
    void receive(const QString &id, const QJsonObject &frame);
    void details();
    ApiClient *m_client;
    MonitorCanvas *m_canvas;
    QTimer *m_timer;
    QComboBox *m_source, *m_mark;
    QPushButton *m_pause, *m_last;
    QLabel *m_meta, *m_status, *m_code, *m_crop, *m_fixed, *m_detailFrame, *m_health, *m_diagNote;
    QList<QLabel *> m_times;
    QLabel *m_beforeTitle, *m_afterTitle;
    QPushButton *m_beforeZoom, *m_afterZoom;
    QPixmap m_beforeImage, m_afterImage;
    QJsonObject m_frame;
    qint64 m_generation = -1;
};
