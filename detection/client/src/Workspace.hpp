#pragma once
#include <QString>

class QApplication;
class QLabel;
class QWidget;
class QTableView;
class EventLogModel;

namespace Workspace
{
void applyTheme(QApplication &app);
QWidget *header(QLabel *role, QLabel *connection, QLabel *stream);
QWidget *summary(EventLogModel *events);
void fractionBars(QTableView *view);
void table(QTableView *view, int stateColumn, int stretchColumn, const QString &empty);
void showStatus(QLabel *label, bool online, const QString &message);
} // namespace Workspace
