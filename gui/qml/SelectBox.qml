import QtQuick
import QtQuick.Controls.Basic
CheckBox {
    id: box
    property var app: ApplicationWindow.window
    implicitHeight: 32
    implicitWidth: text.length ? 8+label.implicitWidth : 30
    padding: 0
    focusPolicy: Qt.StrongFocus
    opacity: enabled ? 1 : .45
    indicator: Rectangle {
        x: 5
        y: Math.round((box.height-height)/2)
        width: 18; height: 18; radius: 5
        border.width: box.visualFocus ? 2 : 1
        border.color: !box.app ? "transparent" : box.visualFocus ? box.app.focusRing : box.checked || box.hovered ? box.app.accent : box.app.faint
        color: !box.app ? "transparent" : box.checked ? box.app.accent : box.hovered ? box.app.hover : box.app.field
        Glyph { visible: box.checked; anchors.centerIn: parent; width: 14; height: 14; name: "check"; ink: box.app ? box.app.primaryInk : "white"; weight: 2.6 }
    }
    contentItem: UiText { id: label; leftPadding: 28; text: box.text }
}
