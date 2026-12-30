import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

Item {
    id: tabs
    required property var app
    required property var labels
    required property int current
    property string prefix: "tab"
    signal activated(int index)
    implicitHeight: 42
    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: tabs.app.divider }
    Row {
        height: parent.height
        spacing: tabs.width<760 ? 4 : 14
        Repeater {
            model: tabs.labels
            delegate: AbstractButton {
                id: tab
                required property int index
                required property string modelData
                readonly property bool chosen: tabs.current===index
                objectName: tabs.prefix+"-"+index
                height: tabs.height
                width: Math.min(title.implicitWidth+20, (tabs.width-(tabs.labels.length-1)*parent.spacing)/tabs.labels.length)
                hoverEnabled: true
                focusPolicy: Qt.StrongFocus
                Accessible.name: modelData
                Accessible.role: Accessible.PageTab
                Accessible.selected: chosen
                onClicked: tabs.activated(index)
                background: Rectangle {
                    radius: 5
                    color: tab.hovered ? tabs.app.hover : "transparent"
                    border.width: tab.visualFocus ? 2 : 0
                    border.color: tabs.app.focusRing
                    Rectangle {
                        visible: tab.chosen; height: 3; radius: 1.5; color: tabs.app.accent
                        anchors.bottom: parent.bottom; width: parent.width
                    }
                }
                contentItem: UiText {
                    id: title
                    horizontalAlignment: Text.AlignHCenter
                    text: tab.modelData
                    font.weight: tab.chosen ? Font.DemiBold : Font.Medium
                    font.pixelSize: tabs.width<760 ? 13 : 14
                    color: tab.chosen ? tabs.app.accent : tab.hovered ? tabs.app.ink : tabs.app.muted
                }
            }
        }
    }
}
