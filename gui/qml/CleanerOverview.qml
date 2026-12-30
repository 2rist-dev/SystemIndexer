import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: page
    required property var desk
    readonly property var app: desk.app
    readonly property var result: desk.overview
    readonly property var groups: (result.groups||[]).filter(function(g){return g.category!=="duplicates"})
    readonly property bool slim: width<730 || height<415
    readonly property var colors: desk.paletteColors
    readonly property bool marked:desk.markedGroups.length>0
    readonly property var segments:groups.map(function(g){return {bytes:!page.marked||page.desk.markedGroups.indexOf(g.category)>=0?g.bytes:0}})
    readonly property real bytesTotal: segments.reduce(function(n,g){return n+g.bytes},0)
    readonly property int filesTotal: groups.reduce(function(n,g){return n+(!page.marked||page.desk.markedGroups.indexOf(g.category)>=0?g.count:0)},0)
    readonly property bool safeGroups: !page.marked || page.desk.markedGroups.some(function(x){return ["temp","crash_dumps","browser_cache"].indexOf(x)>=0})
    spacing: desk.shortWindow?9:16
    RowLayout {
        Layout.fillWidth:true;spacing:10
        CleanerFilters { desk:page.desk;Layout.fillWidth:true;Layout.maximumWidth:680 }
        Item {Layout.fillWidth:true;visible:page.width>850}
        FlatButton {
            text:page.marked?"Выбранные":"Все файлы";glyph:"folder";hint:"Открыть полный список для проверки"
            visible:page.width>740
            onClicked:page.desk.showMarked(false)
        }
    }
    Rectangle {
        visible:page.slim;Layout.fillWidth:true;implicitHeight:48
        radius:8;color:page.app.field;border.color:page.app.divider
        RowLayout {
            anchors.fill:parent; anchors.leftMargin:13;anchors.rightMargin:8;spacing:10
            UiText {text:page.app.bytes(page.bytesTotal,1);font.weight:Font.DemiBold;font.pixelSize:18}
            UiText {Layout.fillWidth:true;text:"для проверки  ·  "+page.app.number(page.filesTotal)+" объектов";color:page.app.muted;font.pixelSize:13}
            FlatButton {text:"К списку";subtle:true;onClicked:page.desk.showMarked(false)}
            FlatButton {text:"Для карантина";primary:true;enabled:page.safeGroups;onClicked:page.desk.showMarked(true)}
        }
    }
    RowLayout {
        Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0
        spacing:page.width>1100?30:22
        Rectangle {
            id: summary
            visible:!page.slim
            Layout.preferredWidth:Math.min(400,Math.max(260,page.width*.336))
            Layout.fillHeight:true;Layout.minimumHeight:0
            color:page.app.field;radius:13;border.color:page.app.divider
            ColumnLayout {
                anchors.fill:parent;anchors.margins:summary.height<430?14:22
                spacing:summary.height<430?8:15
                RowLayout {
                    spacing:8
                    UiText {text:page.marked?"Выбрано категорий · "+page.desk.markedGroups.length:"Результат проверки";font.pixelSize:16;font.weight:Font.DemiBold; Layout.fillWidth:true}
                    Glyph {name:"scan"; ink:page.app.accent;width:18;height:18}
                }
                Item {
                    id: graph
                    Layout.fillHeight:true;Layout.fillWidth:true; Layout.minimumHeight:95
                    readonly property int side: Math.max(2,Math.min(width-8,height,246))
                    Canvas {
                        id: ring
                        anchors.centerIn:parent; width:graph.side;height:width
                        property var dataSet: page.segments
                        property var colors: page.colors
                        property color base: page.app.divider
                        onColorsChanged:requestPaint()
                        onBaseChanged:requestPaint()
                        onDataSetChanged:requestPaint()
                        onVisibleChanged:if(visible)requestPaint()
                        onPaint:{
                            var ctx=getContext("2d")
                            ctx.reset()
                            var mid=width/2
                            var stroke=Math.max(9,Math.min(20,width*.078))
                            var radius=Math.max(0,mid-stroke/2-3)
                            ctx.lineWidth=stroke;ctx.lineCap="butt";ctx.strokeStyle=base
                            ctx.beginPath();ctx.arc(mid,mid,radius,0,Math.PI*2);ctx.stroke()
                            var start=-Math.PI/2
                            var total=0
                            dataSet.forEach(function(g){total+=g.bytes})
                            if(!total)return
                            for(var i=0;i<dataSet.length;i++){
                                var slice=(dataSet[i].bytes/total)*Math.PI*2
                                var gap=Math.min(slice*.12,.022)
                                if(slice>.0001){
                                    ctx.strokeStyle=colors[i]
                                    ctx.beginPath();ctx.arc(mid,mid,radius,start+gap/2,start+slice-gap/2);ctx.stroke()
                                }
                                start+=slice
                            }
                        }
                    }
                    Column {
                        anchors.centerIn:parent; spacing:graph.side>174?4:1
                        UiText { text:"Для проверки";anchors.horizontalCenter:parent.horizontalCenter;color:page.app.muted;font.pixelSize:graph.side>170?13:11 }
                        UiText {
                            anchors.horizontalCenter:parent.horizontalCenter; text:page.app.bytes(page.bytesTotal,1)
                            font.pixelSize:Math.max(14,Math.min(31,graph.side*.13)); font.weight:Font.DemiBold
                            font.letterSpacing:-.6
                        }
                        UiText {visible:graph.side>154;anchors.horizontalCenter:parent.horizontalCenter;text:page.app.number(page.filesTotal)+" объектов";color:page.app.muted;font.pixelSize:12}
                    }
                }
                UiText {
                    Layout.fillWidth:true;wrapMode:Text.WordWrap
                    text:!page.safeGroups?"Доступна только ручная проверка. Нажмите «Выбранные», чтобы посмотреть список.":"Объём включает личные файлы. Перед очисткой проверьте, что подходит для карантина."
                    color:page.app.muted; font.pixelSize:13;lineHeight:1.12
                }
                FlatButton {
                    objectName:"cleaner-eligible"; enabled:page.safeGroups
                    primary:true;Layout.fillWidth:true; implicitHeight:40
                    glyph:"shield";text:"Кандидаты в карантин";pad:9
                    hint:"Только служебные файлы. Подтверждение потребуется отдельно."
                    onClicked:page.desk.showMarked(true)
                }
                FlatButton {
                    visible:summary.height>430;Layout.fillWidth:true;subtle:true;implicitHeight:32
                    text:"Сравнить дубликаты"; glyph:"copy"
                    onClicked:page.desk.files("duplicates",false)
                }
            }
        }
        ColumnLayout {
            Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;Layout.minimumWidth:0
            spacing:3
            RowLayout {
                Layout.fillWidth:true;Layout.preferredHeight:34;Layout.rightMargin:35;spacing:8
                FlatButton { visible:page.marked; objectName:"cleaner-clear-groups";glyph:"close";hint:"Очистить выбор категорий";subtle:true;implicitHeight:30;onClicked:page.desk.markedGroups=[] }
                UiText { Layout.fillWidth:true;text:"Категории";font.pixelSize:17;font.weight:Font.DemiBold }
                UiText { text:"Объекты";color:page.app.muted;font.pixelSize:12;horizontalAlignment:Text.AlignRight;Layout.preferredWidth:78 }
                UiText { text:"Объём";color:page.app.muted;font.pixelSize:12;horizontalAlignment:Text.AlignRight;Layout.preferredWidth:91 }
            }
            Rectangle {Layout.fillWidth:true;implicitHeight:1;color:page.app.divider}
            ListView {
                id: categories
                Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;Layout.minimumWidth:0
                model:page.groups
                boundsBehavior:Flickable.StopAtBounds
                clip:true;maximumFlickVelocity:6500;flickDeceleration:2000
                ScrollBar.vertical:Rail{policy:categories.contentHeight>categories.height?ScrollBar.AsNeeded:ScrollBar.AlwaysOff}
                WheelHandler { target:null; acceptedDevices:PointerDevice.Mouse; onWheel:function(e){page.app.wheelScroll(categories,e.angleDelta.y);e.accepted=true} }
                delegate: AbstractButton {
                    id: item
                    required property var modelData
                    required property int index
                    readonly property var row:modelData
                    readonly property color tone:page.colors[index]
                    objectName:"cleaner-group-"+row.category
                    width:Math.max(0,categories.width-9)
                    height:Math.max(40,Math.min(68,Math.floor(categories.height/Math.max(1,categories.count))))
                    focusPolicy:Qt.StrongFocus;hoverEnabled:true
                    Accessible.name:row.label+", "+page.app.number(row.count)+" объектов, "+page.app.bytes(row.bytes)
                    onClicked:page.desk.files(row.category,false)
                    background:Rectangle {
                        color:item.hovered?page.app.hover:"transparent"
                        radius:6;border.color:page.app.focusRing;border.width:item.visualFocus?2:0
                        Rectangle {anchors.bottom:parent.bottom;height:1;width:parent.width;color:page.app.divider;visible:!item.hovered&&!item.visualFocus}
                    }
                    contentItem: RowLayout {
                        spacing:8
                        SelectBox {
                            objectName:"cleaner-mark-"+item.row.category
                            checked:page.desk.markedGroups.indexOf(item.row.category)>=0
                            Accessible.name:"Отметить категорию "+item.row.label
                            onClicked:page.desk.markGroup(item.row.category)
                        }
                        Rectangle {
                            implicitWidth:30;implicitHeight:30;radius:8
                            color:Qt.alpha(item.tone,page.app.dark ? 0.135 : 0.095)
                            Glyph { visible:item.y+item.height/2-categories.contentY<categories.height-9; width:17;height:17; anchors.centerIn:parent;name:page.desk.icons[item.row.category]||"file";ink:item.tone }
                        }
                        UiText {
                            text:item.row.label;Layout.fillWidth:true;Layout.minimumWidth:0
                            font.pixelSize:14;font.weight:Font.Medium
                        }
                        Rectangle {
                            visible:categories.width>568
                            Layout.preferredWidth:Math.min(150,categories.width*.17)
                            implicitHeight:5;radius:3;color:page.app.divider
                            Rectangle {color:item.tone;height:parent.height;radius:3;width:page.result.total_bytes && item.row.bytes ? Math.max(2,parent.width*item.row.bytes/page.result.total_bytes) : 0}
                        }
                        UiText {text:page.app.number(item.row.count);color:page.app.muted;Layout.preferredWidth:78;horizontalAlignment:Text.AlignRight;font.pixelSize:13}
                        UiText {text:page.app.bytes(item.row.bytes,1);Layout.preferredWidth:91;horizontalAlignment:Text.AlignRight;font.weight:Font.DemiBold}
                        Glyph {visible:item.y+item.height/2-categories.contentY<categories.height-9;name:"right";ink:item.hovered?page.app.accent:page.app.faint;implicitWidth:16;implicitHeight:16}
                    }
                }
            }
        }
    }
    RowLayout {
        visible:!page.desk.shortWindow
        Layout.fillWidth:true;spacing:9
        Glyph {name:"shield";ink:page.app.accent;implicitWidth:16;implicitHeight:16}
        UiText {Layout.fillWidth:true;font.pixelSize:12;color:page.app.muted;text:"Анализ не меняет файлы. В карантин попадает только то, что вы подтвердите."}
        UiText {font.pixelSize:12;color:page.app.faint;text:page.result.elapsed!==undefined?page.app.number(page.result.elapsed)+" мс":""}
    }
}
