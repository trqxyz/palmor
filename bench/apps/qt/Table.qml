import QtQuick
import QtQuick.Controls

ApplicationWindow {
    width: 800; height: 600; visible: true; title: "table"; color: "white"
    TopButton { id: button; text: "Update every 10th row"; onClicked: rows.update() }
    TableView {
        anchors { top: button.bottom; left: parent.left; right: parent.right; bottom: parent.bottom }
        clip: true
        model: Rows { id: rows }
        columnWidthProvider: () => width / 4
        rowHeightProvider: () => 28
        ScrollBar.vertical: ScrollBar {}
        delegate: Rectangle {
            required property string display
            required property bool changed
            implicitWidth: 200
            implicitHeight: 28
            color: changed ? "#e8f5e9" : "white"
            Text { x: 12; anchors.verticalCenter: parent.verticalCenter; text: display; font.pixelSize: 14; color: "#222" }
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: "#ddd" }
        }
    }
}
