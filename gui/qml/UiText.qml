
import QtQuick
import QtQuick.Controls.Basic
Text {
    id: t
    property var ui: ApplicationWindow.window
    textFormat: Text.PlainText
    color: ui ? ui.ink : "#888888"
    font.family: "Segoe UI"
    font.pixelSize: 14
    font.hintingPreference: Font.PreferVerticalHinting
    verticalAlignment: Text.AlignVCenter
    elide: Text.ElideRight
    renderType: Text.QtRendering
}
