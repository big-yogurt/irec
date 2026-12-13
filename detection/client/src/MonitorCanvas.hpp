#pragma once
#include <QWidget>
#include <QJsonArray>
#include <QPixmap>

class MonitorCanvas : public QWidget
{
  public:
    explicit MonitorCanvas(QWidget *parent = nullptr);
    void display(const QJsonObject &frame);
    void clear(const QString &text);
    void highlight(int slot);

  protected:
    void paintEvent(QPaintEvent *) override;

  private:
    QPixmap m_image;
    QJsonArray m_marks;
    QSize m_source;
    QString m_message;
    int m_slot = 0;
};
