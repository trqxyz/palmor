import QtQuick
import QtQuick.Controls

ApplicationWindow {
    width: 800; height: 600; visible: true; title: "Animation"; color: "white"
    Repeater {
        model: 500
        Rectangle {
            id: dot
            required property int index
            // Each dot starts at its own point of 2 s there, 2 s back
            readonly property int phase: index * 37 % 4000
            readonly property bool there: phase < 2000
            property real t
            x: index % 25 * 30 + 60 * t
            y: Math.floor(index / 25) * 28 + 40 * t
            width: 16; height: 16; radius: 8
            color: "#00c853"
            opacity: 1 - 0.6 * t
            SequentialAnimation on t {
                NumberAnimation {
                    from: dot.there ? dot.phase / 2000 : 2 - dot.phase / 2000
                    to: dot.there ? 1 : 0
                    duration: 2000 - dot.phase % 2000
                }
                SequentialAnimation {
                    loops: Animation.Infinite
                    NumberAnimation { to: dot.there ? 0 : 1; duration: 2000; easing.type: Easing.InOutQuad }
                    NumberAnimation { to: dot.there ? 1 : 0; duration: 2000; easing.type: Easing.InOutQuad }
                }
            }
        }
    }
}
