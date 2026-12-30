
import QtQuick
import QtQuick.Controls.Basic
ComboBox {
    id: c
    property var ui: ApplicationWindow.window
    property string label: ""
    implicitWidth: 144
    implicitHeight: 36
    font.family: "Segoe UI"
    font.pixelSize: 14
    leftPadding: 11
    rightPadding: 30
    hoverEnabled: true
    Accessible.name: label || displayText
    opacity: enabled ? 1 : 0.5
    contentItem: UiText { text: c.displayText }
    background: Rectangle {
        radius: 7
        color: c.ui ? c.ui.field : "transparent"
        border.width: c.visualFocus ? 2 : 1
        border.color: !c.ui ? "transparent" : c.visualFocus ? c.ui.accent : c.hovered ? c.ui.muted : c.ui.dividerStrong
    }
    indicator: Glyph {
        x: c.width-26
        anchors.verticalCenter: parent.verticalCenter
        width: 16
        height: 16
        name: "chevron"
        ink: c.ui ? c.ui.muted : "#808080"
    }
    delegate: ItemDelegate {
        id: item
        required property int index
        required property var modelData
        width: c.popup.availableWidth
        height: 34
        contentItem: UiText { text: item.modelData; color: c.currentIndex===item.index ? c.ui.accent : c.ui.ink }
        background: Rectangle { radius: 5; color: item.index===c.highlightedIndex ? c.ui.hover : "transparent" }
    }
    popup: Popup {
        y: c.height+4
        width: Math.max(implicitWidth,c.width)
        padding: 5
        margins: 6
        implicitHeight: Math.min(300,contentItem.implicitHeight+10)
        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            model: c.popup.visible ? c.delegateModel : null
            currentIndex: c.highlightedIndex
            ScrollIndicator.vertical: ScrollIndicator {}
        }
        background: Rectangle { radius: 9; color: c.ui ? c.ui.raised : "transparent"; border.color: c.ui ? c.ui.dividerStrong : "transparent" }
    }
}
