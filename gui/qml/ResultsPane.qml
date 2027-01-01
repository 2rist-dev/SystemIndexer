
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Item {
    id: pane
    required property var app
    readonly property bool tree: app.mode==="tree"
    readonly property bool changes:app.mode==="changes"
    readonly property bool errors:app.mode==="errors"
    readonly property bool cleaner:app.mode==="cleaner"
    readonly property bool duplicates:app.mode==="duplicate_candidates"||app.mode==="verified_duplicates"
    readonly property bool checkedFiles:app.mode==="verified_duplicates"
    readonly property bool scope:tree&&!!app.searchBox.text.trim()
    readonly property bool small:body.width<761
    readonly property bool dates:!errors && !checkedFiles && !small
    readonly property real dateWidth:142
    readonly property real sizeWidth:93
    readonly property real gap:small?10:16
    readonly property real nameWidth:Math.max(133,Math.min(app.preferences.nameWidth,body.width*(small?0.34:0.40)))
    readonly property real effectiveName:errors?Math.min(body.width*0.28,230):nameWidth
    readonly property bool showPath:!tree || scope
    readonly property int entryHeight:app.rowHeight
    readonly property bool moving:list.moving || changing
    readonly property bool atStart:list.contentY-list.originY<2 && app.baseOffset===0
    readonly property real contentY:list.contentY-list.originY
    readonly property int picked:app.selectionCount
    property bool editing:false
    property bool changing:false
    property real pendingY:0
    property string selectionStart:""
    readonly property int maxMapHeight:Math.max(85,body.height-(pane.app.showFilters?286:262))
    readonly property real mapHeight:Math.min(maxMapHeight,Math.max(85,app.preferences.mapHeight||Math.min(280,body.height*.37)))
    function preservePosition(incoming,keep){
        if(!app.rows.length || !incoming.length)return keep
        var top=Math.max(0,Math.min(app.rows.length-1,Math.floor(keep/entryHeight)))
        var row=app.rows[top]
        var current=activeRow()
        if(current){
            var to=incoming.findIndex(function(r){return r.id===current.id && r.path===current.path})
            Qt.callLater(function(){if(pane.visible && pane.app.rows===incoming)list.currentIndex=to})
        }
        if(top===0 && app.baseOffset===0)return keep
        var at=incoming.findIndex(function(r){return r.id===row.id && r.path===row.path})
        return at>=0?Math.max(0,keep+(at-top)*entryHeight):keep
    }
    function selectRange(to,append) {
        var start=selectionStart?app.rows.findIndex(function(r){return r.path===selectionStart}):-1
        if(start<0){
            start=list.currentIndex<0?to:list.currentIndex
            selectionStart=app.rows[start].path||""
        }
        app.pickRange(start,to,append)
        list.currentIndex=to
        list.positionViewAtIndex(to,ListView.Contain)
    }
    function fileWheel(delta){app.wheelScroll(list,delta)}
    function position(y) {
        changing=true
        pendingY=y
        restore.restart()
    }
    function focusList(){list.forceActiveFocus();if(list.currentIndex<0&&list.count)list.currentIndex=0}
    function focusAddress(){
        editing=true
        address.text=app.pathText
        address.forceActiveFocus()
        address.selectAll()
    }
    function sortBy(key) {
        if(!tree||scope)return
        app.preferences.ascending=app.preferences.sortKey===key?!app.preferences.ascending:key==="name"
        app.preferences.sortKey=key
        app.request(false)
    }
    function activeRow(){
        return list.currentIndex>=0 && list.currentIndex<app.rows.length ? app.rows[list.currentIndex] : null
    }
    function key(event){
        var r=activeRow()
        if(tree && (event.matches(StandardKey.Copy) || event.matches(StandardKey.Cut) ||
            event.matches(StandardKey.Paste) || event.key===Qt.Key_F2 || event.key===Qt.Key_Delete && !event.modifiers ||
            event.key===Qt.Key_N && event.modifiers===(Qt.ControlModifier|Qt.ShiftModifier))){
            event.accepted=true
            if(app.fileBusy)return
            if(event.matches(StandardKey.Paste)){app.pasteFiles();return}
            if(event.key===Qt.Key_N){app.createFolder();return}
            if(!picked && r)app.pick(r,false)
            if(event.key===Qt.Key_Delete)app.trashFiles()
            else if(event.key===Qt.Key_F2)app.renameFile()
            else app.copyFiles(event.matches(StandardKey.Cut))
        }else if(event.matches(StandardKey.Copy) || tree && event.key===Qt.Key_C && event.modifiers===(Qt.ControlModifier|Qt.ShiftModifier)){
            if(picked)app.copySelection()
            else if(r)app.copyText(r.path)
            event.accepted=true
        }else if(event.matches(StandardKey.SelectAll)){
            app.selectAllVisible();event.accepted=true
        }else if(r && (event.modifiers&Qt.ShiftModifier) && (event.key===Qt.Key_Down||event.key===Qt.Key_Up)){
            var to=Math.max(0,Math.min(app.rows.length-1,list.currentIndex+(event.key===Qt.Key_Down?1:-1)))
            selectRange(to,!!(event.modifiers&Qt.ControlModifier));event.accepted=true
        }else if(r&&event.key===Qt.Key_Space){
            selectionStart=r.path||"";app.pick(r,true);event.accepted=true
        }else if(r&&(event.key===Qt.Key_Return||event.key===Qt.Key_Enter)){
            app.activate(r);event.accepted=true
        }else if(r&&(event.key===Qt.Key_Menu||event.key===Qt.Key_F10&&(event.modifiers&Qt.ShiftModifier))){
            app.showMenu(r);event.accepted=true
        }else if(event.key===Qt.Key_Backspace&&tree){
            app.up();event.accepted=true
        }
    }
    Timer {
        id:restore;interval:1
        onTriggered:{
            list.forceLayout()
            list.contentY=list.originY+Math.max(0,Math.min(pane.pendingY,list.contentHeight-list.height))
            pane.changing=false
        }
    }
    component HeaderButton: AbstractButton {
        id:header
        padding:0
        required property string keyName
        property bool alignRight:false
        property bool sorted:enabled&&pane.app.preferences.sortKey===keyName
        height:32;implicitHeight:32
        objectName:"sort-"+keyName
        enabled:pane.tree&&!pane.scope
        hoverEnabled:true
        onClicked:pane.sortBy(keyName)
        background:Rectangle {radius:4;color:header.hovered&&header.enabled?pane.app.hover:"transparent";border.color:pane.app.focusRing;border.width:header.visualFocus?2:0}
        contentItem:Item{
            Row {
                x:header.alignRight?parent.width-width:0
                height:parent.height;spacing:5
                UiText {
                    text:header.text;font.pixelSize:12;font.weight:Font.Medium;height:parent.height
                    color:header.sorted?pane.app.accent:pane.app.muted
                }
                Glyph {
                    visible:header.sorted
                    anchors.verticalCenter:parent.verticalCenter
                    name:pane.app.preferences.ascending?"up":"down";ink:pane.app.accent
                    width:14;height:14
                }
            }
        }
    }
    ColumnLayout {
        id:body
        anchors.fill:parent
        anchors.leftMargin:pane.app.margin;anchors.rightMargin:pane.app.margin
        anchors.topMargin:pane.app.narrow?12:17
        anchors.bottomMargin:9
        spacing:9
        RowLayout {
            Layout.fillWidth:true;spacing:8
            UiText {
                font.pixelSize:23;font.weight:Font.DemiBold;font.letterSpacing:-0.4
                text:pane.app.currentTitle
                Layout.maximumWidth:Math.max(190,body.width-240)
            }
            UiText {
                visible:pane.app.rows.length>0
                text:pane.app.number(pane.app.baseOffset+pane.app.rows.length)+(pane.app.hasMore?"+":"")
                color:pane.app.muted;font.pixelSize:15
            }
            Item {Layout.fillWidth:true}
            FlatButton {
                objectName:"folder-sync";glyph:"refresh";visible:pane.tree && !!pane.app.pathText
                enabled:!pane.app.indexBusy && !pane.app.fileBusy
                hint:"Сверить эту папку и всё её содержимое с диском"
                onClicked:pane.app.checkFolder(pane.app.pathText)
            }
            FlatButton {
                objectName:"map-toggle"
                visible:pane.tree
                enabled:!pane.scope
                selected:pane.app.preferences.showMap
                text:pane.small?"Карта":"Карта ресурсов"
                glyph:"map"
                onClicked:{pane.app.preferences.showMap=!pane.app.preferences.showMap;pane.app.requestMap()}
            }
            FlatButton {
                objectName:"stop-query"
                visible:pane.app.busy&&!pane.app.readingMore&&!pane.app.liveRead
                text:body.width<890?"":"Остановить";hint:"Остановить запрос";glyph:"close";subtle:true
                onClicked:pane.app.cancelQuery()
            }
            FlatButton {
                objectName:"export"
                glyph:"export"
                text:body.width<890?"":"Экспорт"
                hint:"Сохранить загруженные строки в CSV или JSON"
                enabled:!pane.app.busy && !!pane.app.rows.length
                onClicked:pane.app.exportCurrent()
            }
        }
        Rectangle {
            visible:pane.cleaner
            Layout.fillWidth:true
            implicitHeight:cleanerNote.implicitHeight+20
            color:pane.app.control;radius:7;border.color:pane.app.divider
            UiText {
                id:cleanerNote
                anchors.fill:parent;anchors.margins:10
                text:"Режим анализа. Файлы не удаляются без отдельного подтверждения. Перед карантином проверьте список, причину и размер каждого объекта."
                wrapMode:Text.WordWrap;color:pane.app.muted
            }
        }
        RowLayout {
            visible:pane.tree
            Layout.fillWidth:true
            spacing:4
            FlatButton {objectName:"back";glyph:"back";subtle:true;hint:"Назад  ·  Alt + ←";enabled:pane.app.history.length>0;onClicked:pane.app.back()}
            FlatButton {objectName:"forward";glyph:"forward";subtle:true;hint:"Вперёд  ·  Alt + →";enabled:pane.app.future.length>0;onClicked:pane.app.forward()}
            FlatButton {objectName:"up";glyph:"up";subtle:true;hint:"На уровень выше  ·  Alt + ↑";enabled:pane.app.parentId!==null;onClicked:pane.app.up()}
            Rectangle {
                Layout.fillWidth:true;Layout.preferredHeight:37;Layout.minimumWidth:0
                Layout.leftMargin:4
                color:pane.app.field
                border.color:pane.app.dividerStrong;radius:7
                clip:true
                MouseArea {anchors.fill:parent;onClicked:pane.focusAddress();cursorShape:Qt.IBeamCursor}
                Flickable {
                    id:crumbs
                    anchors.fill:parent;anchors.leftMargin:5;anchors.rightMargin:40
                    visible:!pane.editing;clip:true
                    contentWidth:chain.width;contentHeight:height
                    boundsBehavior:Flickable.StopAtBounds
                    onContentWidthChanged:Qt.callLater(function(){crumbs.contentX=Math.max(0,crumbs.contentWidth-crumbs.width)})
                    Row {
                        id:chain;spacing:0;height:parent.height
                        FlatButton {objectName:"all-roots";glyph:"home";text:pane.app.ancestors.length?"":"Все диски";subtle:true;hint:"Корень";height:31;anchors.verticalCenter:parent.verticalCenter;onClicked:pane.app.navigate(null)}
                        Repeater {
                            model:pane.app.ancestors
                            delegate:Row {
                                required property var modelData
                                height:parent.height
                                Glyph {anchors.verticalCenter:parent.verticalCenter;name:"right";width:13;height:13;ink:pane.app.faint}
                                FlatButton {
                                    anchors.verticalCenter:parent.verticalCenter
                                    height:31;pad:7;subtle:true
                                    text:modelData.name
                                    width:Math.min(225,implicitWidth)
                                    onClicked:pane.app.navigate(modelData.id)
                                }
                            }
                        }
                    }
                }
                FlatButton {visible:!pane.editing;glyph:"copy";subtle:true;hint:"Копировать путь";enabled:!!pane.app.pathText;anchors.right:parent.right;anchors.verticalCenter:parent.verticalCenter;onClicked:pane.app.copyText(pane.app.pathText)}
                Field {
                    id:address
                    objectName:"address"
                    anchors.fill:parent
                    visible:pane.editing
                    placeholderText:"Путь к папке в индексе"
                    onActiveFocusChanged:if(!activeFocus)pane.editing=false
                    onAccepted:{pane.editing=false;pane.app.navigate(null,text.trim())}
                    Keys.onEscapePressed:function(e){pane.editing=false;e.accepted=true;pane.focusList()}
                }
            }
            FlatButton {glyph:"link";subtle:true;hint:"Ввести путь  ·  Ctrl + L";onClicked:pane.focusAddress()}
        }
        RowLayout {
            Layout.fillWidth:true
            visible:pane.tree
            enabled:!pane.app.fileBusy
            spacing:6
            FlatButton {objectName:"file-copy";text:body.width<890?"":"Копировать";glyph:"copy";hint:"Копировать выбранные объекты  ·  Ctrl + C";enabled:pane.picked>0;onClicked:pane.app.copyFiles(false)}
            FlatButton {objectName:"file-cut";text:body.width<890?"":"Вырезать";glyph:"cut";hint:"Переместить выбранные объекты  ·  Ctrl + X";enabled:pane.picked>0;onClicked:pane.app.copyFiles(true)}
            FlatButton {objectName:"file-paste";text:body.width<890?"":"Вставить";glyph:"paste";hint:"Вставить в текущую папку  ·  Ctrl + V";enabled:!!pane.app.pathText&&pane.app.fileClipboard.paths.length>0;onClicked:pane.app.pasteFiles()}
            FlatButton {objectName:"file-mkdir";text:body.width<890?"":"Новая папка";glyph:"folder-add";hint:"Создать папку в текущем расположении  ·  Ctrl + Shift + N";enabled:!!pane.app.pathText;onClicked:pane.app.createFolder()}
            FlatButton {objectName:"file-rename";text:body.width<890?"":"Переименовать";glyph:"edit";hint:"Переименовать один выбранный объект  ·  F2";enabled:pane.picked===1;onClicked:pane.app.renameFile()}
            FlatButton {objectName:"file-trash";text:body.width<890?"":"В корзину";glyph:"trash";danger:true;hint:"Переместить выбранные объекты в Корзину Windows  ·  Delete";enabled:pane.picked>0;onClicked:pane.app.trashFiles()}
            Item {Layout.fillWidth:true}
            UiText {visible:pane.app.fileBusy;text:"Выполняется…";color:pane.app.muted;font.pixelSize:12}
        }
        TreeMap {
            id:resourceMap
            app:pane.app
            visible:pane.app.mapVisible
            Layout.fillWidth:true
            Layout.fillHeight:false
            Layout.preferredHeight:pane.mapHeight
            Layout.maximumHeight:pane.mapHeight
            Layout.minimumHeight:75
        }
        Item {
            Layout.fillWidth:true;Layout.preferredHeight:12;Layout.topMargin:-7;Layout.bottomMargin:-7
            visible:pane.app.mapVisible
            objectName:"map-resize"
            activeFocusOnTab:true
            Accessible.name:"Высота карты. Стрелки вверх и вниз, Home для сброса"
            Accessible.role:Accessible.Slider
            function adjust(y){pane.app.preferences.mapHeight=Math.max(85,Math.min(y,pane.maxMapHeight))}
            Keys.onUpPressed:adjust(resourceMap.height-24)
            Keys.onDownPressed:adjust(resourceMap.height+24)
            Keys.onPressed:function(e){if(e.key===Qt.Key_Home){pane.app.preferences.mapHeight=0;e.accepted=true}}
            Rectangle {anchors.centerIn:parent;width:62;height:3;radius:1.5;color:splitter.containsMouse||parent.activeFocus?pane.app.accent:pane.app.dividerStrong}
            MouseArea {
                id:splitter;anchors.fill:parent;cursorShape:Qt.SplitVCursor;hoverEnabled:true
                property real original:0
                property real startY:0
                onPressed:function(mouse){original=resourceMap.height;startY=mapToItem(pane,0,mouse.y).y}
                onPositionChanged:function(mouse){if(pressed)parent.adjust(original+mapToItem(pane,0,mouse.y).y-startY)}
                onDoubleClicked:pane.app.preferences.mapHeight=0
                ToolTip.visible:containsMouse&&!pressed
                ToolTip.delay:650
                ToolTip.text:"Потяните для изменения высоты. Двойной щелчок вернёт исходный размер."
            }
        }
        RowLayout {
            Layout.fillWidth:true
            visible:pane.duplicates
            spacing:8
            FlatButton {text:"По размеру";selected:!pane.checkedFiles;onClicked:pane.app.go("duplicate_candidates")}
            FlatButton {objectName:"compare";text:"Сравнить содержимое";glyph:"check";selected:pane.checkedFiles;onClicked:{pane.app.go("verified_duplicates");pane.app.request(false,false,"verified_duplicates")}}
            UiText {Layout.fillWidth:true;Layout.minimumWidth:0;text:"До 2 000 файлов · до 64 МБ · 32 с";color:pane.app.muted;font.pixelSize:12;wrapMode:Text.WordWrap}
        }
        UiText {
            Layout.fillWidth:true
            visible:pane.duplicates||pane.errors||pane.cleaner||pane.app.mode==="empty"||pane.app.mode==="tools"
            font.pixelSize:13;color:pane.app.muted;wrapMode:Text.WordWrap
            text:pane.errors?"Программа сохранила известные записи в недоступных папках.":
                 pane.cleaner?(pane.app.message||"Анализ временных файлов и кэшей по индексу."):
                 pane.duplicates?(pane.app.message||(!pane.checkedFiles?"Совпадение размера ещё не означает, что содержимое одинаковое.":"Проверка по байтам выполняется только по запросу.")):
                 pane.app.mode==="empty"?"Папки без дочерних записей в индексе. Среди них могут быть недоступные папки.":
                 "Найденные по имени инструменты разработки и утилиты. Версии не проверяются."
        }
        Rectangle {
            Layout.fillWidth:true;Layout.preferredHeight:34
            color:pane.app.field;radius:5
            RowLayout {
                anchors.fill:parent;anchors.leftMargin:10;anchors.rightMargin:17;spacing:pane.gap
                HeaderButton {
                    keyName:"name";text:"Имя"
                    Layout.preferredWidth:pane.effectiveName;Layout.maximumWidth:pane.effectiveName
                    Layout.minimumWidth:pane.effectiveName
                    Rectangle { x:parent.width+pane.gap/2; height:15;width:1;anchors.verticalCenter:parent.verticalCenter;color:pane.app.dividerStrong }
                }
                UiText {
                    visible:pane.changes||pane.checkedFiles
                    text:pane.changes?"Действие":"Группа"
                    color:pane.app.muted;font.pixelSize:12;Layout.preferredWidth:pane.changes?104:59
                }
                UiText { Layout.fillWidth:true;Layout.minimumWidth:0;text:pane.errors?"Путь":pane.showPath?"Расположение":"Тип";font.pixelSize:12;color:pane.app.muted }
                UiText {visible:pane.errors||pane.cleaner;Layout.preferredWidth:body.width*0.31;text:pane.cleaner?"Категория":"Причина";color:pane.app.muted;font.pixelSize:12}
                HeaderButton {visible:pane.dates;keyName:"mtime";text:pane.changes?"Событие":"Изменён";Layout.preferredWidth:pane.dateWidth}
                HeaderButton {visible:!pane.errors;keyName:"size";text:"Размер";alignRight:true;Layout.preferredWidth:pane.sizeWidth}
            }
            MouseArea {
                x:10+pane.effectiveName+pane.gap/2-5
                width:11;height:parent.height
                cursorShape:Qt.SplitHCursor
                property real previous:0
                onPressed:function(mouse){previous=mapToItem(pane,mouse.x,0).x}
                onPositionChanged:function(mouse){
                    if(!pressed)return
                    var pos=mapToItem(pane,mouse.x,0).x
                    pane.app.preferences.nameWidth=Math.max(133,Math.min(body.width*0.4,pane.effectiveName+(pos-previous)))
                    previous=pos
                }
            }
        }

        Item {
            Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:40
            Layout.topMargin:-8
            clip:true
            ListView {
                id:list
                objectName:"file-list"
                anchors.fill:parent
                model:pane.visible?pane.app.rows:[]
                reuseItems:true
                cacheBuffer:2200
                maximumFlickVelocity:6500
                flickDeceleration:2200
                boundsBehavior:Flickable.StopAtBounds
                keyNavigationEnabled:true
                activeFocusOnTab:true
                highlightMoveDuration:0
                highlightResizeDuration:0
                clip:true
                ScrollBar.vertical:Rail{}
                WheelHandler {
                    target:null
                    acceptedDevices:PointerDevice.Mouse
                    onWheel:function(event){pane.app.wheelScroll(list,event.angleDelta.y);event.accepted=true}
                }
                Keys.onPressed:function(e){pane.key(e)}
                onContentYChanged:{
                    if(!pane.visible||pane.changing||!moving||pane.app.busy||contentHeight<=height)return
                    if(contentY+height>contentHeight-320 && verticalVelocity>=0)pane.app.request(true)
                    else if(contentY<220 && verticalVelocity<0 && pane.app.baseOffset>0)pane.app.request(true,true)
                }
                onCurrentIndexChanged:if(activeFocus && currentIndex>=count-2 && pane.app.hasMore && !pane.changing)pane.app.request(true)
                delegate:Item {
                    id:row
                    required property int index
                    required property var modelData
                    readonly property var r:modelData
                    readonly property bool chosen:pane.app.selected[r.path]===true
                    readonly property bool focusHere:list.activeFocus&&list.currentIndex===index
                    objectName:"result-"+index
                    width:list.width
                    height:pane.entryHeight
                    Accessible.role:Accessible.ListItem
                    Accessible.name:(r.name||"")+"  "+(r.path||"")+"  "+pane.app.bytes(r.bytes)
                    Accessible.selected:chosen
                    Accessible.onPressAction:pane.app.activate(r)
                    Rectangle {
                        anchors.fill:parent
                        anchors.topMargin:1
                        radius:5
                        color:row.chosen ? pane.app.selectionFill : hover.hovered || row.focusHere ? pane.app.hover : "transparent"
                        border.width:row.focusHere?1:0
                        border.color:pane.app.focusRing
                    }
                    Rectangle {
                        height:1;color:pane.app.divider
                        anchors.bottom:parent.bottom;anchors.left:parent.left;anchors.right:parent.right
                        visible:!row.chosen&&!row.focusHere
                        opacity:0.65
                    }
                    RowLayout {
                        anchors.fill:parent;anchors.leftMargin:10;anchors.rightMargin:17
                        spacing:pane.gap
                        RowLayout {
                            Layout.preferredWidth:pane.effectiveName;Layout.minimumWidth:pane.effectiveName;Layout.maximumWidth:pane.effectiveName
                            spacing:9
                            Glyph {
                                name:pane.errors?"alert":pane.app.typeIcon(row.r)
                                ink:pane.errors?pane.app.warn:pane.app.typeInk(row.r)
                                implicitWidth:18;implicitHeight:18
                            }
                            UiText {
                                Layout.minimumWidth:0;Layout.fillWidth:true
                                text:row.r.name || ""
                                font.pixelSize:pane.app.preferences.compact?13:14
                                elide:Text.ElideMiddle
                                font.weight:row.r.kind===1?Font.Medium:Font.Normal
                            }
                        }
                        UiText {
                            visible:pane.changes||pane.checkedFiles
                            text:pane.changes?pane.app.actionText(row.r.action)||"":row.r.group?"№ "+row.r.group:""
                            Layout.preferredWidth:pane.changes?104:59;font.pixelSize:13
                            color:pane.changes?pane.app.actionColor(row.r.action):pane.app.blue
                        }
                        UiText {
                            Layout.fillWidth:true;Layout.minimumWidth:0
                            text:{
                                if(pane.errors)return row.r.path || ""
                                if(pane.showPath){
                                    var path=row.r.path||""
                                    if(row.r.action==="renamed" && row.r.previous_path)return row.r.previous_path
                                    return path.endsWith(row.r.name)&&path.length>row.r.name.length?path.slice(0,-row.r.name.length):path
                                }
                                if(row.r.kind===1)return row.r.parent===null?"Корневая папка":"Папка"
                                if(row.r.kind===2)return "Ссылка"
                                var ext=row.r.name.lastIndexOf(".")
                                return ext<=0?"Файл":row.r.name.slice(ext+1).toUpperCase()
                            }
                            color:row.chosen?pane.app.ink:pane.app.muted;elide:Text.ElideMiddle;horizontalAlignment:Text.AlignLeft;font.pixelSize:13
                        }
                        UiText {visible:pane.errors||pane.cleaner;Layout.preferredWidth:body.width*0.31;text:row.r.info||"";color:pane.cleaner?pane.app.muted:pane.app.warn;font.pixelSize:13;elide:Text.ElideRight}
                        UiText {visible:pane.dates;Layout.preferredWidth:pane.dateWidth;text:pane.app.when(row.r.mtime);color:pane.app.muted;font.pixelSize:13}
                        UiText {visible:!pane.errors;Layout.preferredWidth:pane.sizeWidth;text:row.r.kind===2?"—":pane.app.bytes(row.r.bytes);horizontalAlignment:Text.AlignRight;font.pixelSize:13;font.weight:Font.Medium}
                    }
                    HoverHandler {id:hover}
                    ToolTip.delay:750
                    ToolTip.visible:hover.hovered && !list.moving
                    ToolTip.text:(row.r.path||"")+(row.r.info?"\n"+row.r.info:row.r.mtime?"\n"+pane.app.when(row.r.mtime):"")
                    MouseArea {
                        anchors.fill:parent
                        acceptedButtons:Qt.LeftButton|Qt.RightButton
                        onClicked:function(mouse){
                            list.forceActiveFocus(Qt.MouseFocusReason)
                            if(mouse.button===Qt.LeftButton && mouse.modifiers&Qt.ShiftModifier){
                                pane.selectRange(row.index,!!(mouse.modifiers&Qt.ControlModifier));return
                            }
                            list.currentIndex=row.index
                            pane.selectionStart=row.r.path||""
                            if(mouse.button===Qt.RightButton)pane.app.showMenu(row.r)
                            else pane.app.pick(row.r,!!(mouse.modifiers&Qt.ControlModifier))
                        }
                        onDoubleClicked:function(mouse){if(mouse.button===Qt.LeftButton)pane.app.activate(row.r)}
                    }
                }
            }
            Column {
                visible:!list.count
                anchors.centerIn:parent;spacing:7
                width:Math.min(parent.width-20,470)
                Glyph {visible:!pane.app.busy && parent.parent.height>105;anchors.horizontalCenter:parent.horizontalCenter;name:pane.app.problem?"alert":pane.tree?"empty":pane.changes?"history":"find";ink:pane.app.muted;width:27;height:27}
                UiText {
                    width:parent.width;horizontalAlignment:Text.AlignHCenter;font.pixelSize:17;font.weight:Font.DemiBold
                    text:pane.app.busy?"Загрузка…":pane.app.problem?"Не удалось загрузить данные":pane.errors?"Ошибок нет":pane.changes?"Пока нет изменений":
                        pane.tree&&!pane.scope&&!pane.app.filtered?"Папка пуста":"Ничего не найдено"
                }
                UiText {
                    width:parent.width;horizontalAlignment:Text.AlignHCenter;color:pane.app.muted
                    visible:!!text && parent.parent.height>90
                    text:pane.app.busy||pane.app.problem?"":pane.changes?"Здесь появятся события после обновления индекса.":
                        pane.app.filtered||pane.app.mode==="search"||pane.scope?"Измените запрос или сбросьте фильтры.":""
                    wrapMode:Text.WordWrap
                }
            }
        }
        RowLayout {
            Layout.fillWidth:true
            spacing:6
            visible:pane.app.rows.length>0
            FlatButton {
                glyph:"copy";text:pane.picked>1?"Копировать пути ("+pane.picked+")":"Копировать путь"
                hint:"Копировать выбранные пути  ·  "+(pane.tree?"Ctrl + Shift + C":"Ctrl + C")
                enabled:pane.picked>0
                objectName:"copy-selection"
                onClicked:pane.app.copySelection()
            }
            FlatButton {objectName:"clear-selection";visible:pane.picked>0;glyph:"close";subtle:true;hint:"Снять выбор";onClicked:pane.app.clearSelection()}
            UiText {
                Layout.fillWidth:true;Layout.minimumWidth:0
                text:pane.picked===1 ? Object.keys(pane.app.selected)[0] : pane.picked>1 ? "Выбрано: "+pane.picked :
                    (pane.app.number(pane.app.baseOffset+1)+" – "+pane.app.number(pane.app.baseOffset+pane.app.rows.length)+(pane.app.hasMore?"  ·  Есть ещё":""))
                leftPadding:5;font.pixelSize:12;color:pane.app.muted;elide:Text.ElideMiddle
            }
            FlatButton {
                visible:pane.app.baseOffset>0;enabled:!pane.app.busy
                glyph:"left";hint:"Предыдущая страница";objectName:"previous"
                onClicked:pane.app.request(true,true)
            }
            FlatButton {
                visible:pane.app.hasMore;enabled:!pane.app.busy
                text:"Ещё";glyph:"down";objectName:"more"
                onClicked:pane.app.request(true)
            }
        }
    }
}
