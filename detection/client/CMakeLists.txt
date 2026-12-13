cmake_minimum_required(VERSION 3.16)
project(detection-client LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

# Qt6: виджеты, сети, HTTP-клиент.
find_package(Qt6 6.4 REQUIRED COMPONENTS Core Widgets Network WebSockets)

# Share the actual client implementation between the app and transport tests.
add_library(detection_http STATIC
    src/ApiClient.cpp
    src/ApiClient.hpp
    src/api/backups/fetchBackup.cpp
    src/api/backups/startBackup.cpp
    src/api/cameras/calibrateCamera.cpp
    src/api/cameras/createCamera.cpp
    src/api/cameras/deactivateCamera.cpp
    src/api/cameras/updateCamera.cpp
    src/api/cameras/fetchCalibrationFrame.cpp
    src/api/cameras/fetchCameras.cpp
    src/api/cameras/fetchMonitor.cpp
    src/api/cameras/discoverUsb.cpp
    src/api/events/connectLive.cpp
    src/api/events/fetchEvents.cpp
    src/api/events/fetchRecent.cpp
    src/api/keys/createKey.cpp
    src/api/keys/fetchKeys.cpp
    src/api/keys/renewKey.cpp
    src/api/keys/revokeKey.cpp
    src/api/models/fetchModels.cpp
    src/api/models/publishModel.cpp
    src/api/models/registerModel.cpp
    src/api/reports/fetchReport.cpp
    src/api/reports/fetchStats.cpp
    src/api/retrain/createRetrainRequest.cpp
    src/api/retrain/fetchRetrainRequests.cpp
    src/api/session/fetchSession.cpp
    src/api/thresholds/fetchThresholds.cpp
    src/api/thresholds/setThresholds.cpp
    src/api/training/cancelTrainingJob.cpp
    src/api/training/createTrainingDataset.cpp
    src/api/training/createTrainingJob.cpp
    src/api/training/fetchTrainingJobs.cpp
    src/api/training/publishTrainingJob.cpp
    src/api/inspectFile.cpp
)
target_include_directories(detection_http PUBLIC src)
target_link_libraries(detection_http PUBLIC Qt6::Core Qt6::Network Qt6::WebSockets)

set(SOURCES
    src/MonitorPage.cpp src/MonitorCanvas.cpp
    src/ConfigurationPages.cpp src/Workspace.cpp src/WorkspaceTable.cpp src/Journal.cpp
    src/MainWindow.cpp
    src/MainWindowLayout.cpp
    src/AdminPanel.cpp src/AddSource.cpp
    src/MediaReview.cpp
    src/EventLogModel.cpp
    src/CameraStatusModel.cpp
    src/LoginDialog.cpp
    src/StatsModel.cpp
)

set(HEADERS
    src/MainWindow.hpp
    src/AdminPanel.hpp
    src/MediaReview.hpp
    src/EventLogModel.hpp
    src/CameraStatusModel.hpp
    src/LoginDialog.hpp
    src/StatsModel.hpp
)

add_library(workstation STATIC ${SOURCES} ${HEADERS})
target_link_libraries(workstation PUBLIC detection_http Qt6::Widgets)
qt_add_executable(detection-client src/main.cpp)
qt_add_resources(detection-client "theme" PREFIX "/" BASE src FILES src/workstation.qss)
target_link_libraries(detection-client PRIVATE workstation)

target_link_libraries(detection-client PRIVATE
    Qt6::Core
    Qt6::Widgets
    detection_http
)

target_include_directories(detection-client PRIVATE src)

set_target_properties(detection-client PROPERTIES
    WIN32_EXECUTABLE TRUE
    MACOSX_BUNDLE TRUE
)
include(CTest)
if(BUILD_TESTING)
    find_package(Qt6 REQUIRED COMPONENTS Test)
    qt_add_executable(workspace_test tests/WorkspaceTest.cpp)
    target_link_libraries(workspace_test PRIVATE workstation Qt6::Test)
    qt_add_resources(workspace_test "theme" PREFIX "/" BASE src FILES src/workstation.qss)
    add_test(NAME workspace COMMAND workspace_test)
    set_tests_properties(workspace PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen" TIMEOUT 30)
    qt_add_executable(journal_requests_test tests/JournalRequests.cpp)
    target_include_directories(journal_requests_test PRIVATE src)
    target_link_libraries(journal_requests_test PRIVATE detection_http Qt6::Test)
    qt_add_executable(admin_actions_test tests/AdminActions.cpp src/AdminPanel.cpp src/AddSource.cpp src/AdminPanel.hpp)
    target_link_libraries(admin_actions_test PRIVATE detection_http Qt6::Widgets Qt6::Test)
    add_test(NAME admin_actions COMMAND admin_actions_test)
    set_tests_properties(admin_actions PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen" TIMEOUT 30)
    add_test(NAME journal_requests COMMAND journal_requests_test)
    qt_add_executable(display_models_test tests/DisplayModels.cpp
        src/EventLogModel.cpp src/StatsModel.cpp src/CameraStatusModel.cpp)
    target_include_directories(display_models_test PRIVATE src)
    target_link_libraries(display_models_test PRIVATE Qt6::Widgets Qt6::Test)
    add_test(NAME display_models COMMAND display_models_test)
    qt_add_executable(media_review_test tests/MediaReviewTest.cpp)
    target_include_directories(media_review_test PRIVATE src)
    target_link_libraries(media_review_test PRIVATE workstation Qt6::Test)
    add_test(NAME media_review COMMAND media_review_test)
    set_tests_properties(media_review PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen" TIMEOUT 30)
endif()
