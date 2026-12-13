//! Главное окно рабочего места оператора.
//! Вкладки: Журнал, Камеры, Статистика, Настройки.

#pragma once

#include <QMainWindow>

class ApiClient;
class AdminPanel;
class EventLogModel;
class CameraStatusModel;
class StatsModel;
class QTabWidget;
class QTableView;
class QComboBox;
class QDoubleSpinBox;
class QLabel;
class QTimer;
class QPushButton;
class QDateTimeEdit;

class MainWindow : public QMainWindow
{
    Q_OBJECT

public:
    explicit MainWindow(QWidget *parent = nullptr);

    void setApiClient(ApiClient *client);

private slots:
    void onRefreshEvents();
    void onRefreshCameras();
    void onRefreshStats();
    void onRefreshThresholds();
    void onApplyThresholds();

private:
    void buildUi();
    void updateJournal(const QJsonArray &events);
    void buildJournal();
    void buildThresholds();
    void buildRequests();
    QComboBox *m_scope = nullptr;
    bool m_allCameras = false;
    QLabel *m_role = nullptr;
    QLabel *m_warning = nullptr;
    void loadHistory(int page);

    ApiClient *m_client = nullptr;
    QTabWidget *m_tabs = nullptr;

    // Журнал.
    EventLogModel *m_eventModel = nullptr;
    QTableView *m_eventView = nullptr;
    QDateTimeEdit *m_journalFrom = nullptr;
    QDateTimeEdit *m_journalTo = nullptr;
    QPushButton *m_previous = nullptr;
    QPushButton *m_next = nullptr;
    QLabel *m_pageLabel = nullptr;
    int m_page = -1;
    QComboBox *m_cameraFilter = nullptr;
    QTimer *m_autoRefreshTimer = nullptr;

    // Камеры.
    CameraStatusModel *m_cameraModel = nullptr;
    QTableView *m_cameraView = nullptr;

    // Статистика.
    QWidget *m_statsTab = nullptr;
    StatsModel *m_statsModel = nullptr;
    QTableView *m_statsView = nullptr;
    QDateTimeEdit *m_statsFrom = nullptr;
    QDateTimeEdit *m_statsTo = nullptr;

    // Настройки.
    QDoubleSpinBox *m_confidenceSpin = nullptr;
    QDoubleSpinBox *m_sharpnessSpin = nullptr;
    QLabel *m_thresholdVersion = nullptr;
    QLabel *m_recovered = nullptr;
    QLabel *m_liveStatus = nullptr;
    QLabel *m_connection = nullptr;
    QWidget *m_settingsTab = nullptr;
    QPushButton *m_applyThresholds = nullptr;
    int m_settingsVersion = 0;
    AdminPanel *m_admin = nullptr;
    QPushButton *m_retrain = nullptr;
};
