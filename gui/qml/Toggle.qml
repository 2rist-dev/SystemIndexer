
import QtQuick
import QtQuick.Controls.Basic
Switch {
    id: toggle
    property var ui: ApplicationWindow.window
    implicitHeight: 34
    implicitWidth: text.length ? 56+caption.implicitWidth : 44
    padding: 1
    spacing: 10
    opacity: enabled ? 1 : 0.45
    indicator: Rectangle {
        x: 1
        y: Math.round((toggle.height-height)/2)
        implicitWidth: 40; implicitHeight: 22
        width: 40; height: 22; radius: 11
        color: !toggle.ui ? "transparent" : toggle.checked ? toggle.ui.accent : toggle.ui.control
        border.width: toggle.visualFocus ? 2 : 1
        border.color: !toggle.ui ? "transparent" : toggle.visualFocus ? toggle.ui.focusRing : toggle.checked ? toggle.ui.accent : toggle.ui.muted
        Rectangle {
            width: 14; height: 14; radius: 7
            x: 4 + toggle.visualPosition * 18
            y: 4
            color: !toggle.ui ? "transparent" : toggle.checked ? toggle.ui.primaryInk : toggle.ui.muted
        }
    }
    contentItem: Item {
        UiText {
            id: caption
            x: 50
            width: Math.max(0,parent.width-50)
            height: parent.height
            text: toggle.text
        }
    }
}
