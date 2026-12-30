cmake_minimum_required(VERSION 3.21)
project(compare-qt LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE Release)
endif()
find_package(Qt6 REQUIRED COMPONENTS Quick QuickControls2)
qt_standard_project_setup(REQUIRES 6.5)
qt_add_executable(compare-qt main.cpp)
qt_add_qml_module(compare-qt URI Compare VERSION 1.0
  QML_FILES TopButton.qml Counter.qml Todos.qml Table.qml Anim.qml
  SOURCES rows.h)
target_link_libraries(compare-qt PRIVATE Qt6::Quick Qt6::QuickControls2)
