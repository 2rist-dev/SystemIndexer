
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: nav
    required property var app
    color: app.side
    property bool slim: app.narrow
    property bool shortWindow: height < 665
    property int itemHeight: shortWindow ? Math.min(34,Math.floor((height-98)/13)) : (height < 745 ? 35 : 40)
    clip:true
    component NavItem: AbstractButton {
        id: b
        required property string page
        required property string glyph
        property bool chosen: nav.app.mode===page || page==="overview"&&nav.app.mode==="search" ||
            page==="duplicate_candidates" && nav.app.mode==="verified_duplicates" ||
            page==="diagnostics" && nav.app.mode==="errors"
        objectName:"nav-"+page
        text:page==="registry" ? "Реестр и ПО" : nav.app.titles[page]
        width:parent.width
        height:nav.itemHeight
        Accessible.name:text
        hoverEnabled:true
        focusPolicy:Qt.StrongFocus
        onActiveFocusChanged:if(activeFocus && parent===sections)navScroll.reveal(b)
        ToolTip.visible:hovered && nav.slim && !chosen
        ToolTip.text:text
        ToolTip.delay:300
        onClicked:nav.app.go(page)
        background:Rectangle {
            radius:7
            color:b.chosen||b.down ? nav.app.selectionFill : b.hovered ? nav.app.hover : "transparent"
            border.width:b.visualFocus?2:0
            border.color:nav.app.focusRing
        }
        contentItem:Item {
            Glyph {
                x:nav.slim?(parent.width-width)/2:12
                anchors.verticalCenter:parent.verticalCenter
                name:b.glyph
                ink:b.chosen?nav.app.accent:b.hovered?nav.app.ink:nav.app.muted
                width:19;height:19
            }
            UiText {
                x:43
                visible:!nav.slim
                width:Math.max(0,parent.width-48)
                height:parent.height
                text:b.text
                font.weight:b.chosen?Font.DemiBold:Font.Medium
                color:b.chosen ? nav.app.accent : nav.app.ink
            }
            Rectangle {
                visible:b.page==="scan" && nav.app.indexBusy && !nav.slim
                width:6;height:6;radius:3;x:parent.width-16;anchors.verticalCenter:parent.verticalCenter
                color:nav.app.paused?nav.app.warn:nav.app.blue
            }
        }
    }
    component SectionLabel: UiText {
        leftPadding:12
        visible:!nav.slim&&!nav.shortWindow
        width:parent.width
        height:29
        color:nav.app.faint
        font.pixelSize:12
        font.weight:Font.DemiBold
    }
    ColumnLayout {
        anchors.fill:parent
        anchors.leftMargin:nav.slim?9:13
        anchors.rightMargin:nav.slim?9:13
        anchors.bottomMargin:nav.shortWindow?7:14
        spacing:0
        Item {
            Layout.fillWidth:true
            Layout.preferredHeight:nav.shortWindow?56:nav.slim?73:85
            Item {
                width:34;height:34;x:nav.slim?(parent.width-width)/2:8
                anchors.verticalCenter:parent.verticalCenter
                Canvas {
                    id:mark
                    anchors.fill:parent
                    property color tint:nav.app.accent
                    property color halo:nav.app.side
                    property color edge:nav.app.ink
                    onTintChanged:requestPaint()
                    onHaloChanged:requestPaint()
                    onEdgeChanged:requestPaint()
                    onPaint:{
                        var c=getContext("2d")
                        c.reset();c.lineCap="round";c.lineJoin="round";c.lineWidth=2.4
                        c.strokeStyle=tint
                        c.beginPath();c.moveTo(2,10);c.lineTo(15.8,3);c.lineTo(29.6,10);c.lineTo(15.8,17);c.closePath();c.stroke()
                        c.globalAlpha=0.8
                        c.beginPath();c.moveTo(2,16);c.lineTo(15.8,23);c.lineTo(26,18);c.stroke()
                        c.globalAlpha=0.62
                        c.beginPath();c.moveTo(2,22);c.lineTo(15.8,29);c.lineTo(21,26.5);c.stroke()
                        c.globalAlpha=1;c.fillStyle=halo;c.strokeStyle=halo
                        c.beginPath();c.arc(23.5,21,7.7,0,Math.PI*2);c.fill()
                        c.strokeStyle=edge;c.lineWidth=2.1
                        c.beginPath();c.arc(23.5,21,5.5,0,Math.PI*2);c.stroke()
                        c.beginPath();c.moveTo(27.7,25);c.lineTo(32,29.4);c.stroke()
                    }
                }
            }
            UiText {visible:!nav.slim;x:51;height:parent.height;text:"SystemIndexer";font.pixelSize:19;font.letterSpacing:-0.5;font.weight:Font.DemiBold}
        }
        Flickable {
            id:navScroll
            function reveal(item){
                if(item.y<contentY)contentY=item.y
                else if(item.y+item.height>contentY+height)contentY=item.y+item.height-height
            }
            onHeightChanged:Qt.callLater(function(){
                for(var i=0;i<sections.children.length;i++){
                    var item=sections.children[i]
                    if(item.activeFocus || item.chosen){navScroll.reveal(item);break}
                }
            })
            Layout.fillWidth:true
            Layout.fillHeight:true
            clip:true
            maximumFlickVelocity:6500
            flickDeceleration:2200
            boundsBehavior:Flickable.StopAtBounds
            contentWidth:width
            contentHeight:sections.implicitHeight
            ScrollBar.vertical: Rail { policy: sections.implicitHeight>parent.height ? ScrollBar.AsNeeded:ScrollBar.AlwaysOff }
            WheelHandler { target:null; acceptedDevices:PointerDevice.Mouse; onWheel:function(event){nav.app.wheelScroll(navScroll,event.angleDelta.y);event.accepted=true} }
            Column {
                id:sections
                width:parent.width
                spacing:nav.shortWindow?1:3
                NavItem {page:"overview";glyph:"find"}
                NavItem {page:"tree";glyph:"folder"}
                NavItem {page:"changes";glyph:"history"}
                Item {width:1;height:nav.shortWindow?7:14}
                SectionLabel {text:"Анализ"}
                NavItem {page:"sizes";glyph:"sizes"}
                NavItem {page:"duplicate_candidates";glyph:"copy"}
                NavItem {page:"empty";glyph:"empty"}
                NavItem {page:"tools";glyph:"apps"}
                Item {width:1;height:nav.shortWindow?4:8}
                SectionLabel {text:"Обслуживание"}
                NavItem {page:"cleaner";glyph:"clean"}
                NavItem {page:"registry";glyph:"registry"}
            }
        }
        Rectangle { Layout.fillWidth:true;Layout.bottomMargin:nav.shortWindow?4:11;Layout.topMargin:5;implicitHeight:1;color:nav.app.divider }
        Column {
            Layout.fillWidth:true
            spacing:nav.shortWindow?1:3
            NavItem {page:"scan";glyph:"scan"}
            NavItem {page:"diagnostics";glyph:"pulse"}
            NavItem {page:"mcp";glyph:"link"}
            NavItem {page:"settings";glyph:"settings"}
        }
    }
}
