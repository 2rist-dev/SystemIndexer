import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

Dialog {
    id: dialog
    required property var app
    property string description: ""
    property string detail: ""
    property string actionText: "Применить"
    property string prefix: "action"
    property bool dangerous: false
    property bool available: true
    property bool acknowledge: false
    property string acknowledgement: "Понимаю, что отменить это действие будет нельзя"
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    focus: true
    width: Math.min(536,app.width-42)
    padding: 22
    closePolicy: Popup.CloseOnEscape
    onOpened: { agree.checked=false;scroll.contentY=0;cancel.forceActiveFocus() }
    background: Rectangle { color: dialog.app.raised; radius: 12; border.color: dialog.app.dividerStrong }
    header: RowLayout {
        spacing: 12
        Item { implicitWidth: 10 }
        Glyph { name: dialog.dangerous ? "alert" : "shield"; ink: dialog.dangerous ? dialog.app.warn : dialog.app.accent; Layout.topMargin: 21 }
        UiText { Layout.fillWidth:true; Layout.rightMargin:20; text:dialog.title; font.pixelSize:20; font.weight:Font.DemiBold; topPadding:21; wrapMode:Text.Wrap }
    }
    contentItem: ColumnLayout {
        spacing: 16
        UiText { Layout.fillWidth:true;Layout.minimumWidth:0; text:dialog.description; wrapMode:Text.WrapAnywhere; maximumLineCount:5; lineHeight:1.12 }
        Rectangle {
            visible:!!dialog.detail; Layout.fillWidth:true
            implicitHeight:Math.min(116,detailText.implicitHeight+24)
            color:dialog.app.field; radius:7; border.color:dialog.app.divider
            Flickable {
                id: scroll
                clip:true; anchors.fill:parent; anchors.margins:10
                contentWidth:width; contentHeight:detailText.implicitHeight
                boundsBehavior:Flickable.StopAtBounds
                ScrollBar.vertical:Rail{}
                WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){dialog.app.wheelScroll(scroll,e.angleDelta.y);e.accepted=true}}
                UiText {
                    id: detailText; width:scroll.width-10; text:dialog.detail
                    color:dialog.app.muted; font.pixelSize:13; wrapMode:Text.WrapAnywhere
                }
            }
        }
        SelectBox {
            id: agree; objectName: dialog.prefix+"-ack"
            visible:dialog.acknowledge; Layout.fillWidth:true
            text:dialog.acknowledgement
        }
        RowLayout {
            Layout.fillWidth:true; spacing:10
            Item { Layout.fillWidth:true }
            FlatButton { id:cancel; objectName:dialog.prefix+"-cancel"; text:"Отмена"; onClicked:dialog.reject() }
            FlatButton {
                objectName:dialog.prefix+"-confirm"; text:dialog.actionText
                enabled:dialog.available && (!dialog.acknowledge || agree.checked)
                danger:dialog.dangerous; primary:!dialog.dangerous
                onClicked:dialog.accept()
            }
        }
    }
}
