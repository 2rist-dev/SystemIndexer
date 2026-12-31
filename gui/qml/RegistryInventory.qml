import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

ColumnLayout {
    id: pane
    required property var desk
    readonly property var app:desk.app
    readonly property bool history:desk.tab===2
    readonly property bool favorite:desk.tab===1
    readonly property bool startup:desk.tab===3
    readonly property bool programs:desk.tab===4
    readonly property var current:desk.record||({})
    readonly property bool canUndo:history && (current.status==="applied" || current.status==="prepared")
    spacing:desk.shortView?7:12
    function loaded(){items.currentIndex=-1;items.positionViewAtBeginning()}
    function focusSearch(){filter.forceActiveFocus();filter.selectAll()}
    function clearSearch(){filter.clear();desk.listFilter=""}
    function displayTitle(r){
        if(history)return desk.actionText(r.action)+"  ·  "+desk.caption(r.name)
        return r.name||""
    }
    function subtitle(r) {
        if(history || favorite)return r.path||""
        if(startup)return r.details||""
        return [r.details,r.version].filter(function(v){return !!v}).join("   ·   ") || "Издатель не указан"
    }
    function open(r){
        if(!r || !r.path)return
        desk.open(r.path,history || startup?r.name:null)
    }
    function trailingLabel(r){
        if(history)return desk.statusText(r.status)
        if(favorite)return r.favorite?"В избранном":"Быстрый переход"
        if(startup)return r.state||""
        return r.bytes?app.bytes(r.bytes):"—"
    }
    function rightInk(r){
        if(history)return r.status==="applied"?app.accent:r.status==="reverted"?app.muted:app.warn
        if(favorite)return r.favorite?app.warn:app.muted
        if(startup)return r.state==="Включено"?app.accent:r.state==="Отключено"?app.muted:app.blue
        return app.ink
    }
    function displayDate(s) {return /^[0-9]{8}$/.test(s)?s.slice(6)+"."+s.slice(4,6)+"."+s.slice(0,4):"—"}
    function details(){
        var r=current
        if(history)return (r.path||"")+"\nДо   ·   "+desk.previewText(r.before)+"\nПосле   ·   "+desk.previewText(r.after)
        if(programs)return [r.location,r.path,r.scope,displayDate(r.date)].filter(function(x){return !!x}).join("\n")
        if(startup)return (r.details||"")+"\n"+(r.path||"Папка автозагрузки")
        return r.path||""
    }
    RowLayout {
        Layout.fillWidth:true;spacing:9
        Field {
            id:filter;objectName:"reg-list-filter"
            Layout.fillWidth:true;Layout.minimumWidth:125;leftPadding:36;rightPadding:31
            placeholderText:pane.history?"Поиск на странице журнала":pane.favorite?"Найти сохранённый раздел":"Поиск по названию или пути"
            text:pane.desk.listFilter
            onTextEdited:pane.desk.listFilter=text
            onTextChanged:if(activeFocus)pane.desk.listFilter=text
            Glyph {name:"find";ink:pane.app.muted;width:17;height:17;x:11;anchors.verticalCenter:parent.verticalCenter}
            FlatButton {visible:!!filter.text;height:30;width:30;subtle:true;hint:"Очистить";glyph:"close";anchors.right:parent.right;anchors.rightMargin:3;anchors.verticalCenter:parent.verticalCenter;onClicked:pane.clearSearch()}
        }
        Choice {
            visible:pane.programs;Layout.preferredWidth:pane.desk.compact?130:163
            label:"Сортировка программ";model:["По имени","По размеру","По дате"]
            currentIndex:pane.desk.listSort;onActivated:pane.desk.listSort=currentIndex
        }
        FlatButton {
            objectName:"reg-windows-settings";visible:pane.startup||pane.programs;glyph:"external"
            text:pane.desk.compact?"Параметры":"Параметры Windows"
            onClicked:if(!Qt.openUrlExternally(pane.startup?"ms-settings:startupapps":"ms-settings:appsfeatures"))pane.desk.error="Не удалось открыть параметры Windows"
        }
        FlatButton {visible:pane.history;glyph:"back";hint:"Предыдущая страница";enabled:pane.desk.offset>0&&!pane.desk.loading;onClicked:{pane.desk.offset-=50;pane.desk.reload()}}
        FlatButton {visible:pane.history;glyph:"forward";hint:"Следующая страница";enabled:!!pane.desk.list.more&&!pane.desk.loading;onClicked:{pane.desk.offset+=50;pane.desk.reload()}}
    }
    RowLayout {
        Layout.fillWidth:true
        UiText {
            Layout.fillWidth:true;Layout.minimumWidth:0;font.pixelSize:13;color:pane.app.muted
            text:(pane.history?"Действия с параметрами":pane.favorite?"Избранное и быстрые переходы":pane.startup?"Записи автозагрузки":"Установленные программы")+
                "   ·   "+pane.app.number(pane.desk.listed.length)+(pane.history && pane.desk.list.count>50?" из "+pane.app.number(pane.desk.list.count):"")
        }
        UiText {font.pixelSize:12;color:pane.app.warn;visible:!!text;text:(pane.desk.list.truncated?"Показана часть записей  ":"")+(pane.desk.list.skipped?"Нет доступа · "+pane.desk.list.skipped:"")}
    }
    Rectangle {
        Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;radius:9;color:pane.app.field;border.color:pane.app.divider
        ListView {
            id:items;objectName:"reg-records";anchors.fill:parent;anchors.margins:6;clip:true;model:pane.desk.listed
            activeFocusOnTab:true;reuseItems:true;boundsBehavior:Flickable.StopAtBounds;maximumFlickVelocity:6500;flickDeceleration:2200
            ScrollBar.vertical:Rail{}
            WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){pane.app.wheelScroll(items,e.angleDelta.y);e.accepted=true}}
            Keys.onPressed:function(e){
                var row=pane.desk.listed[currentIndex]
                if(!row)return
                if(e.key===Qt.Key_Return||e.key===Qt.Key_Enter){pane.open(row);e.accepted=true}
                if(e.key===Qt.Key_Space){pane.desk.record=row;e.accepted=true}
            }
            Keys.onReleased:function(e){if(e.key===Qt.Key_Down||e.key===Qt.Key_Up)pane.desk.record=pane.desk.listed[currentIndex]||null}
            delegate:Rectangle {
                id:line
                required property var modelData
                required property int index
                readonly property var r:modelData
                readonly property bool picked:!!pane.desk.record && pane.desk.record.path===r.path && pane.desk.record.name===r.name && pane.desk.record.id===r.id
                objectName:"reg-record-"+index;width:items.width-7;height:pane.app.preferences.compact?50:60;radius:5
                color:picked?pane.app.selectionFill:hover.hovered?pane.app.hover:"transparent"
                border.color:pane.app.focusRing;border.width:items.activeFocus&&items.currentIndex===index?1:0
                Accessible.role:Accessible.ListItem;Accessible.name:pane.displayTitle(r);Accessible.selected:picked
                RowLayout {
                    anchors.fill:parent;anchors.leftMargin:10;anchors.rightMargin:9;spacing:12
                    Rectangle {
                        Layout.preferredWidth:34;Layout.preferredHeight:34;radius:8;color:pane.app.control
                        Glyph {anchors.centerIn:parent;name:pane.history?"history":pane.favorite?(line.r.favorite?"star":"folder"):pane.startup?"play":"apps";ink:pane.favorite?pane.app.warn:pane.history?pane.app.lavender:pane.startup?pane.app.accent:pane.app.blue}
                    }
                    ColumnLayout {
                        Layout.fillWidth:true;Layout.minimumWidth:0;spacing:3
                        UiText {text:pane.displayTitle(line.r);font.weight:Font.DemiBold;Layout.fillWidth:true;Layout.minimumWidth:0;elide:Text.ElideMiddle}
                        UiText {text:pane.subtitle(line.r);color:pane.app.muted;font.pixelSize:12;Layout.fillWidth:true;Layout.minimumWidth:0;elide:Text.ElideMiddle}
                    }
                    UiText {visible:!pane.favorite&&!pane.desk.compact;Layout.preferredWidth:151;text:pane.history?pane.app.when(line.r.at):line.r.scope||"";font.pixelSize:13;color:pane.app.muted}
                    UiText {visible:pane.programs||pane.startup;Layout.preferredWidth:94;text:pane.startup?line.r.source||"":pane.displayDate(line.r.date);font.pixelSize:13;color:pane.app.muted}
                    UiText {text:pane.trailingLabel(line.r);Layout.preferredWidth:pane.favorite?135:114;color:pane.rightInk(line.r);font.pixelSize:13;horizontalAlignment:Text.AlignRight}
                    Glyph {name:"right";ink:pane.app.faint;implicitWidth:15;implicitHeight:15}
                }
                HoverHandler {id:hover}
                MouseArea {
                    anchors.fill:parent
                    onClicked:{items.currentIndex=line.index;items.forceActiveFocus();pane.desk.record=line.r}
                    onDoubleClicked:pane.open(line.r)
                }
            }
        }
        Column {
            visible:items.count===0;anchors.centerIn:parent;spacing:8;width:parent.width-22
            Glyph {visible:parent.parent.height>126;anchors.horizontalCenter:parent.horizontalCenter;name:pane.history?"history":"find";ink:pane.app.muted;width:29;height:29}
            UiText {width:parent.width;text:pane.desk.loading?"Читаем данные…":pane.history&&!pane.desk.listFilter?"Журнал пока пуст":"Нет записей";font.pixelSize:17;font.weight:Font.DemiBold;horizontalAlignment:Text.AlignHCenter}
            UiText {visible:pane.history&&!pane.desk.loading&&!pane.desk.listFilter && parent.parent.height>85;width:parent.width;horizontalAlignment:Text.AlignHCenter;color:pane.app.muted;text:"Здесь появятся изменения, сделанные через редактор SystemIndexer."}
        }
    }
    Rectangle {
        visible:!!pane.desk.record
        Layout.fillWidth:true;Layout.preferredHeight:pane.desk.shortView?96:136;Layout.minimumHeight:78
        radius:8;border.color:pane.app.divider;color:pane.app.field
        ColumnLayout {
            anchors.fill:parent;anchors.leftMargin:12;anchors.rightMargin:7;anchors.topMargin:6;anchors.bottomMargin:8;spacing:5
            RowLayout {
                Layout.fillWidth:true;spacing:7
                UiText {Layout.fillWidth:true;Layout.minimumWidth:0;text:pane.displayTitle(pane.current);font.weight:Font.DemiBold}
                FlatButton {glyph:"copy";hint:"Копировать сведения";subtle:true;onClicked:pane.app.copyText(pane.details())}
                FlatButton {glyph:"registry";text:"Открыть";enabled:!!pane.current.path;onClicked:pane.open(pane.current)}
                FlatButton {visible:pane.favorite;glyph:"star";text:pane.current.favorite?"Убрать":"В избранное";onClicked:pane.desk.toggleFavorite(pane.current.path)}
                FlatButton {objectName:"reg-undo";visible:pane.history;enabled:pane.canUndo&&!pane.desk.loading;primary:true;glyph:"restore";text:"Откатить";onClicked:pane.desk.preview({action:"undo",id:pane.current.id})}
                FlatButton {glyph:"close";hint:"Закрыть сведения";subtle:true;onClicked:pane.desk.record=null}
            }
            Flickable {
                id:scroll;Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0
                clip:true;boundsBehavior:Flickable.StopAtBounds;contentHeight:detailLabel.implicitHeight;contentWidth:width
                ScrollBar.vertical:Rail{}
                WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){pane.app.wheelScroll(scroll,e.angleDelta.y);e.accepted=true}}
                UiText {id:detailLabel;width:scroll.width-12;text:pane.desk.record?pane.details():"";color:pane.app.muted;font.pixelSize:13;wrapMode:Text.WrapAnywhere;onTextChanged:scroll.contentY=0}
            }
        }
    }
}
