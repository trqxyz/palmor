// `compare-qt counter|todo|table|anim`
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickStyle>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQuickStyle::setStyle("Basic");
    const QString name = app.arguments().value(1);
    QQmlApplicationEngine engine;
    engine.loadFromModule("Compare", name == "todo" ? "Todos" : name == "table" ? "Table" : name == "anim" ? "Anim" : "Counter");
    return engine.rootObjects().isEmpty() ? 1 : app.exec();
}
