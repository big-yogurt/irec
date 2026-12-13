#include "Workspace.hpp"
#include "EventLogModel.hpp"
#include <QApplication>
#include <QFile>
#include <QHBoxLayout>
#include <QPainter>
#include <QLabel>
#include <QVBoxLayout>

void Workspace::applyTheme(QApplication &app)
{
    app.setStyle("Fusion");
    QFile theme(":/workstation.qss");
    if (theme.open(QFile::ReadOnly)) app.setStyleSheet(QString::fromUtf8(theme.readAll()));
}

void Workspace::showStatus(QLabel *label, bool online, const QString &message)
{
    label->setText(message);
    label->setStyleSheet(online ? "color:#72ebcd" : "color:#ffbd80;font-weight:600");
}

QWidget *Workspace::header(QLabel *role, QLabel *connection, QLabel *stream)
{
    auto *bar = new QWidget;
    bar->setObjectName("mast");
    auto *row = new QHBoxLayout(bar);
    row->setContentsMargins(24, 14, 24, 14);
    row->setSpacing(18);
    QPixmap mark(32, 32);
    mark.fill(Qt::transparent);
    QPainter painter(&mark);
    const int bits[] = {0xaa, 0xd3, 0x88, 0xad, 0xf2, 0xa7, 0x94, 0xff};
    for (int y = 0; y < 8; ++y)
        for (int x = 0; x < 8; ++x)
            if (bits[y] & (128 >> x)) painter.fillRect(x * 4, y * 4, 3, 3, QColor("#5ce3ca"));
    painter.end();
    auto *icon = new QLabel;
    icon->setPixmap(mark);
    row->addWidget(icon);
    auto *brand = new QLabel("iREC");
    brand->setObjectName("brand");
    row->addWidget(brand);
    row->addWidget(new QLabel("Контроль маркировки   /   Data Matrix"));
    row->addStretch();
    row->addWidget(stream);
    row->addWidget(connection);
    role->setObjectName("role");
    row->addWidget(role);
    return bar;
}

QWidget *Workspace::summary(EventLogModel *events)
{
    auto *panel = new QWidget;
    auto *row = new QHBoxLayout(panel);
    row->setContentsMargins(0, 0, 0, 0);
    row->setSpacing(12);
    const QStringList titles = {"События в таблице", "Прямое чтение", "После восстановления", "Без чтения"};
    const QStringList colors = {"#344c68", "#00785f", "#235cc5", "#a05609"};
    QList<QLabel *> values;
    for (int i = 0; i < titles.size(); ++i)
    {
        auto *card = new QFrame;
        card->setObjectName("metric");
        auto *box = new QVBoxLayout(card);
        box->setContentsMargins(16, 11, 16, 11);
        box->setSpacing(3);
        box->addWidget(new QLabel(titles[i]));
        auto *value = new QLabel("—");
        value->setStyleSheet("font-size:25px;font-weight:700;color:" + colors[i]);
        values << value;
        box->addWidget(value);
        row->addWidget(card, 1);
    }
    QObject::connect(events, &QAbstractItemModel::modelReset, panel, [events, values] {
        int totals[] = {events->rowCount(), 0, 0, 0};
        int pending = 0;
        for (int i = 0; i < totals[0]; ++i)
        {
            const auto state = events->index(i, 3).data(Qt::UserRole + 1).toString();
            if (state == "decoded")
                ++totals[1];
            else if (state == "decoded_after_recovery")
                ++totals[2];
            else if (state == "recovery_pending")
                ++pending;
            else
                ++totals[3];
        }
        for (int i = 0; i < 4; ++i)
            values[i]->setText(QString::number(totals[i]));
        if (pending)
            values[0]->setText(
                QString("%1   <span style='font-size:12px'>в работе %2</span>").arg(totals[0]).arg(pending));
    });
    return panel;
}
