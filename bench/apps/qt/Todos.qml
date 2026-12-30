import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: window
    property string filter: "all"
    property int remaining: 0
    width: 800; height: 600; visible: true; title: "Todos"; color: "white"

    function count() {
        let n = 0
        for (let i = 0; i < todos.count; i++) if (!todos.get(i).done) n++
        remaining = n
    }
    function toggleAll() {
        const done = remaining > 0
        for (let i = 0; i < todos.count; i++) todos.setProperty(i, "done", done)
        count()
    }
    function clearCompleted() {
        for (let i = todos.count - 1; i >= 0; i--) if (todos.get(i).done) todos.remove(i)
        count()
    }

    ListModel { id: todos }
    Component.onCompleted: {
        for (let i = 0; i < 12; i++) todos.append({ title: "Task " + i, done: false })
        count()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        TopButton { Layout.fillWidth: true; Layout.preferredHeight: 60; text: "Toggle all"; onClicked: toggleAll() }
        TextField {
            Layout.fillWidth: true
            placeholderText: "What needs to be done?"
            onAccepted: if (text.trim()) { todos.append({ title: text.trim(), done: false }); text = ""; count() }
        }
        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: todos
            delegate: Item {
                required property int index
                required property string title
                required property bool done
                width: ListView.view.width
                height: visible ? 34 : 0
                visible: filter === "all" || done === (filter === "completed")
                RowLayout {
                    anchors { fill: parent; leftMargin: 16; rightMargin: 16 }
                    CheckBox { checked: done; onToggled: { todos.setProperty(index, "done", checked); count() } }
                    Text { Layout.fillWidth: true; text: title; font.pixelSize: 16; font.strikeout: done; color: done ? "#999" : "#222" }
                    ToolButton { text: "\u00d7"; onClicked: { todos.remove(index); count() } }
                }
                Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: "#ddd" }
            }
        }
        RowLayout {
            Layout.margins: 8
            Text { Layout.fillWidth: true; text: remaining + " items left"; color: "#666" }
            Repeater {
                model: ["all", "active", "completed"]
                Button { required property string modelData; text: modelData; flat: true; highlighted: filter === modelData; onClicked: filter = modelData }
            }
            Button { text: "Clear completed"; flat: true; onClicked: clearCompleted() }
        }
    }
}
