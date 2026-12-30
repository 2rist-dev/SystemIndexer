import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Flickable {
    id: pane
    required property var app
    readonly property var disks: app.summary.rows||[]
    readonly property bool small: width<780
    readonly property bool details: width>900
    readonly property int colName: Math.min(220,Math.max(111,width*0.19))
    readonly property int colFiles: small?89:107
    readonly property int colSize: small?90:106
    readonly property int gap: small?10:18
    readonly property int rowH: app.preferences.compact ? 42 : small ? 50 : 54
    readonly property int labelWidth: Math.max(130,width*0.25)
    clip:true
    contentWidth:width
    contentHeight:body.implicitHeight+app.margin*2
    maximumFlickVelocity:6500
    flickDeceleration:2200
    boundsBehavior:Flickable.StopAtBounds
    ScrollBar.vertical:Rail{}
    WheelHandler { target:null; acceptedDevices:PointerDevice.Mouse; onWheel:function(event){pane.app.wheelScroll(pane,event.angleDelta.y);event.accepted=true} }
    onVisibleChanged:if(visible)contentY=0

    function proportion(r){return app.totals.bytes>0?r.bytes/app.totals.bytes:0}
    function shareLabel(r){
        var pct=proportion(r)*100
        return pct>0&&pct<0.1 ? "< 0,1 %" : pct.toFixed(1).replace(".",",")+" %"
    }

    component ColumnTitle: UiText {
        font.pixelSize:12;color:pane.app.muted;font.weight:Font.Medium
    }
    component RowHit: AbstractButton {
        id:hit
        hoverEnabled:true;focusPolicy:Qt.StrongFocus
        background:Rectangle {
            radius:5
            color:hit.down?pane.app.selectionFill:hit.hovered||hit.visualFocus?pane.app.hover:"transparent"
            border.width:hit.visualFocus?2:0;border.color:pane.app.focusRing
            Rectangle {anchors.left:parent.left;anchors.right:parent.right;anchors.bottom:parent.bottom;height:1;color:pane.app.divider;visible:!hit.hovered&&!hit.visualFocus}
        }
        Keys.onReturnPressed:clicked()
    }

    ColumnLayout {
        id:body
        x:pane.app.margin;y:pane.app.narrow?16:22
        width:pane.width-2*pane.app.margin
        spacing:0
        RowLayout {
            Layout.fillWidth:true;spacing:12
            ColumnLayout {
                Layout.fillWidth:true;spacing:5
                UiText {Layout.fillWidth:true;text:"Обзор индекса";font.pixelSize:24;font.weight:Font.DemiBold;font.letterSpacing:-0.55}
                UiText {Layout.fillWidth:true;color:pane.app.muted
                    text:pane.app.summaryBusy&&!pane.disks.length?"Загрузка данных…":
                        pane.app.number(pane.app.totals.files)+" файлов   ·   "+pane.app.number(pane.app.totals.dirs)+" папок"
                    font.pixelSize:13}
            }
            FlatButton {
                objectName:"overview-map"
                text:pane.small?"Карта":"Карта ресурсов"
                glyph:"map";subtle:true
                onClicked:{pane.app.preferences.showMap=true;pane.app.go("tree")}
            }
            ColumnLayout {
                spacing:4
                UiText {Layout.alignment:Qt.AlignRight;text:pane.app.bytes(pane.app.totals.bytes);font.pixelSize:24;font.weight:Font.DemiBold;font.letterSpacing:-0.45}
                UiText {Layout.alignment:Qt.AlignRight;text:"Логический размер";color:pane.app.muted;font.pixelSize:12}
            }
        }
        Row {
            Layout.topMargin:20;Layout.fillWidth:true;height:9;spacing:3;clip:true
            Repeater {
                model:pane.disks
                delegate:Rectangle {
                    required property int index
                    required property var modelData
                    height:9;radius:2
                    width:Math.max(0,(body.width-3*Math.max(0,pane.disks.length-1))*pane.proportion(modelData))
                    color:pane.app.diskColors[index%pane.app.diskColors.length]
                    ToolTip.visible:over.hovered;ToolTip.text:modelData.name+"   "+pane.app.bytes(modelData.bytes)
                    HoverHandler{id:over}
                }
            }
        }
        RowLayout {
            Layout.fillWidth:true;Layout.topMargin:19;Layout.bottomMargin:7;Layout.leftMargin:12;Layout.rightMargin:10;spacing:pane.gap
            ColumnTitle {text:"Диск или папка";Layout.preferredWidth:pane.colName}
            ColumnTitle {text:"Доля в индексе";Layout.fillWidth:true;Layout.minimumWidth:0}
            ColumnTitle {text:"Файлы";horizontalAlignment:Text.AlignRight;Layout.preferredWidth:pane.colFiles}
            ColumnTitle {visible:pane.details;text:"Папки";horizontalAlignment:Text.AlignRight;Layout.preferredWidth:90}
            ColumnTitle {text:"Размер";horizontalAlignment:Text.AlignRight;Layout.preferredWidth:pane.colSize}
            Item {Layout.preferredWidth:17}
        }
        Rectangle {Layout.fillWidth:true;implicitHeight:1;color:pane.app.divider}
        Repeater {
            model:pane.disks
            delegate:RowHit {
                id:vol
                required property var modelData
                required property int index
                readonly property var r:modelData
                readonly property color hue:pane.app.diskColors[index%pane.app.diskColors.length]
                objectName:"volume-"+index
                Layout.fillWidth:true;Layout.preferredHeight:pane.rowH
                Accessible.name:r.name+"  "+pane.app.bytes(r.bytes)+". Открыть в индексе"
                ToolTip.delay:650;ToolTip.visible:hovered
                ToolTip.text:r.path+"\n"+pane.app.number(r.dirs)+" папок · "+pane.app.number(r.files)+" файлов\nНедоступно: "+pane.app.number(r.errors)
                onClicked:pane.app.navigate(r.id)
                contentItem:Item {
                    RowLayout {
                        anchors.fill:parent;anchors.leftMargin:12;anchors.rightMargin:10;spacing:pane.gap
                        RowLayout {
                            Layout.preferredWidth:pane.colName;Layout.minimumWidth:pane.colName;Layout.maximumWidth:pane.colName;spacing:11
                            Glyph {name:/^[a-z]:\\$/i.test(vol.r.name)?"drive":"folder";ink:vol.hue;implicitWidth:22;implicitHeight:22}
                            UiText {text:vol.r.name;elide:Text.ElideMiddle;Layout.fillWidth:true;Layout.minimumWidth:0;font.pixelSize:15;font.weight:Font.DemiBold}
                        }
                        RowLayout {
                            Layout.fillWidth:true;Layout.minimumWidth:0;spacing:7
                            Rectangle {
                                visible:body.width>575;Layout.fillWidth:true;Layout.minimumWidth:4;implicitHeight:5;radius:3;color:pane.app.divider
                                Rectangle {width:Math.max(vol.r.bytes?2:0,parent.width*pane.proportion(vol.r));height:parent.height;radius:3;color:vol.hue}
                            }
                            UiText {Layout.preferredWidth:61;text:pane.shareLabel(vol.r);horizontalAlignment:Text.AlignRight;color:pane.app.muted;font.pixelSize:12}
                        }
                        UiText {text:pane.app.number(vol.r.files);horizontalAlignment:Text.AlignRight;Layout.preferredWidth:pane.colFiles}
                        UiText {visible:pane.details;text:pane.app.number(vol.r.dirs);horizontalAlignment:Text.AlignRight;Layout.preferredWidth:90}
                        UiText {text:pane.app.bytes(vol.r.bytes);horizontalAlignment:Text.AlignRight;Layout.preferredWidth:pane.colSize;font.weight:Font.DemiBold}
                        Glyph {name:"right";Layout.preferredWidth:17;Layout.preferredHeight:17;ink:vol.hovered?pane.app.accent:pane.app.faint}
                    }
                }
            }
        }
        RowLayout {Layout.topMargin:21;Layout.bottomMargin:8;Layout.fillWidth:true;spacing:10
            UiText {text:"Крупнейшие файлы";font.pixelSize:19;font.weight:Font.DemiBold;font.letterSpacing:-0.25;Layout.fillWidth:true}
            FlatButton {objectName:"open-sizes";text:"Показать все";glyph:"forward";subtle:true;foreground:pane.app.accent;onClicked:pane.app.go("sizes")}
        }
        Repeater {
            model:pane.visible ? pane.app.rows.slice(0,5) : []
            delegate:RowHit {
                id:big
                required property var modelData
                required property int index
                Layout.preferredHeight:pane.app.preferences.compact?35:43;Layout.fillWidth:true
                Accessible.name:modelData.path+"  "+pane.app.bytes(modelData.bytes)
                objectName:"large-"+index
                ToolTip.delay:600;ToolTip.visible:hovered;ToolTip.text:modelData.path
                onClicked:pane.app.locate(modelData,false)
                contentItem:Item {
                    RowLayout {anchors.fill:parent;anchors.leftMargin:12;anchors.rightMargin:10;spacing:pane.gap
                        RowLayout {spacing:11;Layout.preferredWidth:pane.labelWidth;Layout.minimumWidth:100
                            Glyph {name:pane.app.typeIcon(big.modelData);ink:pane.app.typeInk(big.modelData);implicitWidth:19;implicitHeight:19}
                            UiText {text:big.modelData.name;Layout.fillWidth:true;Layout.minimumWidth:0;elide:Text.ElideMiddle}
                        }
                        UiText {text:big.modelData.path.slice(0,Math.max(0,big.modelData.path.length-big.modelData.name.length));Layout.fillWidth:true;Layout.minimumWidth:0;color:pane.app.muted;elide:Text.ElideRight;horizontalAlignment:Text.AlignLeft;clip:true;font.pixelSize:13}
                        UiText {text:pane.app.bytes(big.modelData.bytes);Layout.preferredWidth:pane.colSize;horizontalAlignment:Text.AlignRight;font.weight:Font.Medium}
                        Glyph {name:"right";Layout.preferredWidth:17;Layout.preferredHeight:17;ink:big.hovered?pane.app.accent:pane.app.faint}
                    }
                }
            }
        }
        UiText {visible:!pane.app.rows.length;color:pane.app.muted;text:pane.app.busy?"Загрузка…":"Нет проиндексированных файлов";Layout.topMargin:12}
    }
}
