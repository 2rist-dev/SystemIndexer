
import QtQuick
import QtQuick.Controls.Basic
TextField {
    id: f
    property var ui: ApplicationWindow.window
    implicitHeight: 36
    color: ui ? ui.ink : "#aaaaaa"
    placeholderTextColor: ui ? ui.muted : "#888888"
    selectionColor: ui ? ui.selectText : "#176751"
    selectedTextColor: "#ffffff"
    font.family: "Segoe UI"
    font.pixelSize: 14
    Accessible.name: placeholderText
    leftPadding: 11
    rightPadding: 11
    topPadding: 0
    bottomPadding: 0
    selectByMouse: true
    verticalAlignment: TextInput.AlignVCenter
    clip: true
    hoverEnabled: true
    opacity: enabled ? 1 : 0.55
    background: Rectangle {
        radius: 7
        color: f.ui ? f.ui.field : "transparent"
        border.width: f.activeFocus ? 2 : 1
        border.color: !f.ui ? "transparent" : f.activeFocus ? f.ui.accent : f.hovered ? f.ui.muted : f.ui.dividerStrong
    }
}
