import QtQuick
import QtQuick.Controls

ApplicationWindow {
    property int value: 0
    width: 800; height: 600; visible: true; title: "Counter"; color: "white"
    TopButton { text: "+1"; onClicked: value++ }
    Text { anchors.centerIn: parent; text: value; font.pixelSize: 48; color: "#222" }
}
