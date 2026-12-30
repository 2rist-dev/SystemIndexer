
import QtQuick
import QtQuick.Controls.Basic
ScrollBar {
    id: bar
    property var ui: ApplicationWindow.window
    implicitWidth: 11
    implicitHeight: 11
    padding: 2
    minimumSize: 0.06
    policy: size<0.9999 ? ScrollBar.AsNeeded : ScrollBar.AlwaysOff
    background: Item {}
    contentItem: Rectangle {
        implicitWidth: 7
        implicitHeight: 7
        radius: 4
        color: !bar.ui ? "#909090" : bar.pressed ? bar.ui.accent : bar.ui.muted
        opacity: bar.size>=0.9999 ? 0 : bar.pressed || bar.hovered ? 0.9 : 0.5
    }
}
