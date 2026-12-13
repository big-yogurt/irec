#include "Workspace.hpp"
#include <QHeaderView>
#include <QLabel>
#include <QPainter>
#include <QStyledItemDelegate>
#include <QTableView>
#include <QVBoxLayout>

namespace
{
class StateCell final : public QStyledItemDelegate
{
  public:
    using QStyledItemDelegate::QStyledItemDelegate;
    void paint(QPainter *p, const QStyleOptionViewItem &opt, const QModelIndex &idx) const override
    {
        QStyleOptionViewItem item(opt);
        initStyleOption(&item, idx);
        const auto text = item.text;
        item.text.clear();
        item.widget->style()->drawControl(QStyle::CE_ItemViewItem, &item, p, item.widget);
        const auto state = idx.data(Qt::UserRole + 1).toString();
        QColor ink("#475c71"), fill("#eaf0f5");
        if (state == "decoded" || state == "hot" || state == "cold")
            ink = "#006751", fill = "#d9f6ec";
        else if (state == "decoded_after_recovery")
            ink = "#174eae", fill = "#e1edff";
        else if (state == "recovery_pending")
            ink = "#653ca2", fill = "#efe9ff";
        else if (state == "error" || state == "recovery_timeout" || state == "degraded")
            ink = "#a32b30", fill = "#ffe5e5";
        else if (state != "no_candidate" && state != "disabled")
            ink = "#8c4c08", fill = "#fff0d6";
        p->save();
        p->setRenderHint(QPainter::Antialiasing);
        const int width = qMin(opt.rect.width() - 16, opt.fontMetrics.horizontalAdvance(text) + 32);
        const QRect badge(opt.rect.left() + 8, opt.rect.center().y() - 12, width, 25);
        p->setPen(Qt::NoPen);
        p->setBrush(fill);
        p->drawRoundedRect(badge, 6, 6);
        p->setBrush(ink);
        p->drawEllipse(QPoint(badge.left() + 11, badge.center().y()), 3, 3);
        p->setPen(ink);
        p->drawText(badge.adjusted(21, 0, -6, 0), Qt::AlignVCenter | Qt::AlignLeft,
                    opt.fontMetrics.elidedText(text, Qt::ElideRight, width - 27));
        p->restore();
    }
    QSize sizeHint(const QStyleOptionViewItem &option, const QModelIndex &index) const override
    {
        return {option.fontMetrics.horizontalAdvance(index.data().toString()) + 54, 40};
    }
};
} // namespace

void Workspace::table(QTableView *view, int stateColumn, int stretchColumn, const QString &empty)
{
    view->setShowGrid(false);
    view->setAlternatingRowColors(true);
    view->setHorizontalScrollMode(QAbstractItemView::ScrollPerPixel);
    view->setItemDelegateForColumn(stateColumn, new StateCell(view));
    auto *header = view->horizontalHeader();
    header->setDefaultAlignment(Qt::AlignLeft | Qt::AlignVCenter);
    header->setSectionResizeMode(QHeaderView::ResizeToContents);
    header->setSectionResizeMode(stretchColumn, QHeaderView::Stretch);
    header->setMinimumSectionSize(82);
    view->verticalHeader()->hide();
    view->verticalHeader()->setDefaultSectionSize(42);
    auto *layout = new QVBoxLayout(view->viewport());
    auto *hint = new QLabel(empty);
    hint->setObjectName("empty");
    hint->setAlignment(Qt::AlignCenter);
    hint->setAttribute(Qt::WA_TransparentForMouseEvents);
    layout->addWidget(hint);
    QObject::connect(view->model(), &QAbstractItemModel::modelReset, hint,
                     [hint, view] { hint->setVisible(view->model()->rowCount() == 0); });
}

namespace
{
class FractionCell final : public QStyledItemDelegate
{
  public:
    using QStyledItemDelegate::QStyledItemDelegate;
    void paint(QPainter *p, const QStyleOptionViewItem &opt, const QModelIndex &idx) const override
    {
        QStyleOptionViewItem item(opt);
        initStyleOption(&item, idx);
        const auto text = item.text;
        item.text.clear();
        item.widget->style()->drawControl(QStyle::CE_ItemViewItem, &item, p, item.widget);
        p->save();
        p->setRenderHint(QPainter::Antialiasing);
        const QRect band(opt.rect.left() + 12, opt.rect.center().y() - 4, opt.rect.width() - 110, 8);
        p->setPen(Qt::NoPen);
        p->setBrush(QColor("#dde7ee"));
        p->drawRoundedRect(band, 4, 4);
        const auto state = idx.data(Qt::UserRole + 1).toString();
        p->setBrush(QColor(state == "decoded"                  ? "#148f7d"
                           : state == "decoded_after_recovery" ? "#477acf"
                                                               : "#cc873e"));
        QRect filled = band;
        filled.setWidth(qRound(band.width() * qBound(0., idx.data(Qt::UserRole + 2).toDouble(), 1.)));
        p->drawRoundedRect(filled, 4, 4);
        p->setPen(QColor("#243955"));
        p->drawText(opt.rect.adjusted(0, 0, -12, 0), Qt::AlignVCenter | Qt::AlignRight, text);
        p->restore();
    }
};
} // namespace

void Workspace::fractionBars(QTableView *view)
{
    view->setItemDelegateForColumn(3, new FractionCell(view));
    view->horizontalHeader()->setSectionResizeMode(3, QHeaderView::Fixed);
    view->setColumnWidth(3, 300);
}
