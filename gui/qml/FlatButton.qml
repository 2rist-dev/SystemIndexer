
import QtQuick
import QtQuick.Controls.Basic
Button {
    id: b
    property var ui: ApplicationWindow.window
    property string glyph: ""
    property string hint: ""
    property bool primary: false
    property bool subtle: false
    property bool selected: false
    property bool danger: false
    property int iconSize: 18
    property color foreground: !ui ? "#888888" : primary ? ui.primaryInk : danger ? ui.bad : selected ? ui.accent : subtle && !hovered ? ui.muted : ui.ink
    property int pad: text.length ? 13 : 0
    implicitHeight: 36
    implicitWidth: text.length ? caption.implicitWidth + (glyph.length ? iconSize+8 : 0)+2*pad : implicitHeight
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    Accessible.name: text || hint
    font.family: "Segoe UI"
    font.pixelSize: 14
    font.weight: primary || selected ? Font.DemiBold : Font.Medium
    leftPadding: pad
    rightPadding: pad
    topPadding: 0
    bottomPadding: 0
    opacity: enabled ? 1 : 0.46
    ToolTip.visible: hint.length > 0 && hovered
    ToolTip.text: hint
    ToolTip.delay: 600
    contentItem: Item {
        Row {
            spacing: b.glyph.length && b.text.length ? 8 : 0
            height: parent.height
            anchors.centerIn: parent
            Glyph {
                visible: b.glyph.length>0
                name: b.glyph
                width: b.iconSize
                height: b.iconSize
                anchors.verticalCenter: parent.verticalCenter
                ink: b.foreground
            }
            UiText {
                id: caption
                visible: b.text.length>0
                height: parent.height
                width: Math.min(implicitWidth,Math.max(0,b.availableWidth-(b.glyph.length ? b.iconSize+8 : 0)))
                text: b.text
                color: b.foreground
                font: b.font
            }
        }
    }
    background: Rectangle {
        radius: 7
        color: !b.ui ? "transparent" : b.primary ? (b.down ? b.ui.accentPressed : b.hovered ? b.ui.accentHover : b.ui.accent) :
          b.down || b.selected ? b.ui.selectionFill : b.hovered ? b.ui.hover : b.subtle ? "transparent" : b.ui.control
        border.width: b.visualFocus ? 2 : b.primary || b.subtle && !b.selected ? 0 : 1
        border.color: !b.ui ? "transparent" : b.visualFocus ? b.ui.focusRing : b.selected ? b.ui.accent : b.ui.dividerStrong
    }
}
