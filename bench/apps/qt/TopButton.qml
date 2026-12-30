import QtQuick
import QtQuick.Controls

Button {
    id: button
    width: parent.width
    height: 60
    background: Rectangle { color: "#00c853" }
    contentItem: Text {
        text: button.text
        color: "white"
        font.pixelSize: 18
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
    }
}
