import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: browser
    required property var desk
    readonly property var app: desk.app
    readonly property var active: desk.isSearch?desk.found:desk.branchData
    readonly property int available: width
    property var branches: []
    property int currentBranch: -1
    property bool folded: false
    property bool treeVisible: true
    spacing:desk.shortView?6:11

    function focusAddress(){address.forceActiveFocus();address.selectAll()}
    function restoreAddress(){address.text=desk.path;address.cursorPosition=address.text.length}
    function focusSearch(){filter.forceActiveFocus();filter.selectAll()}
    function clearSearch(){filter.text="";results.currentIndex=-1}
    function reset(){clearSearch();branches=[];currentBranch=-1}
    function updateTree(){
        var levels=desk.branchData.levels||[]
        var flat=[]
        var activeIndex=-1
        function add(depth){
            if(depth>=levels.length)return
            var level=levels[depth]
            var open=levels[depth+1]?levels[depth+1].parent.toLowerCase():""
            var current=desk.path.toLowerCase()
            for(var i=0;i<level.names.length;i++){
                var name=level.names[i]
                var path=level.parent?level.parent+"\\"+name:name
                var expanded=open===path.toLowerCase()
                var chosen=path.toLowerCase()===current
                if(chosen)activeIndex=flat.length
                flat.push({path:path,name:depth===0?browser.desk.shortRoot(name):name,depth:depth,expanded:expanded&&!(chosen&&browser.folded),chosen:chosen})
                if(expanded && !(chosen&&browser.folded))add(depth+1)
            }
        }
        add(0)
        branches=flat;currentBranch=activeIndex
        Qt.callLater(function(){tree.currentIndex=activeIndex;if(activeIndex>=0)tree.positionViewAtIndex(activeIndex,ListView.Contain)})
    }
    function loaded(){
        restoreAddress();clearSearch();folded=false;updateTree()
        var i=desk.selected?desk.shown.findIndex(function(x){return x.name===desk.selected.name}):-1
        results.currentIndex=i
        Qt.callLater(function(){if(i>=0)results.positionViewAtIndex(i,ListView.Contain);else results.positionViewAtBeginning()})
    }
    function resultsReady(){results.currentIndex=-1;results.positionViewAtBeginning()}
    function navigate(r) {
        if(!r)return
        if(r.chosen){folded=!folded;updateTree()}
        else desk.open(r.path)
    }
    function showRow(r,index){
        results.currentIndex=index
        results.forceActiveFocus()
        desk.select(r)
    }
    function columnWidth(){return Math.max(100,Math.min(240,results.width*0.35))}

    RowLayout {
        Layout.fillWidth:true;spacing:4
        FlatButton {objectName:"reg-back";glyph:"back";hint:"Назад  ·  Alt + ←";subtle:true;enabled:browser.desk.previous.length>0||browser.desk.isSearch;onClicked:browser.desk.back()}
        FlatButton {glyph:"forward";hint:"Вперёд  ·  Alt + →";subtle:true;visible:!browser.desk.compact;enabled:browser.desk.next.length>0;onClicked:browser.desk.forward()}
        FlatButton {glyph:"up";hint:"Выше  ·  Alt + ↑";subtle:true;enabled:browser.desk.path.includes("\\");onClicked:browser.desk.up()}
        Field {
            id:address;objectName:"registry-address";Layout.fillWidth:true;Layout.minimumWidth:120
            Layout.leftMargin:3;placeholderText:"Путь к разделу";Accessible.name:"Путь в реестре"
            leftPadding:36;rightPadding:70
            onAccepted:browser.desk.open(text)
            Keys.onEscapePressed:function(e){browser.restoreAddress();tree.forceActiveFocus();e.accepted=true}
            Glyph {name:"registry"; width:17;height:17;x:11;anchors.verticalCenter:parent.verticalCenter;ink:browser.app.accent}
            Row {
                anchors.right:parent.right;anchors.rightMargin:3;anchors.verticalCenter:parent.verticalCenter
                FlatButton {width:32;height:31;subtle:true;glyph:"copy";hint:"Копировать путь раздела";onClicked:browser.app.copyText(browser.desk.path)}
                FlatButton {objectName:"reg-star";width:32;height:31;selected:browser.desk.starred;subtle:true;glyph:"star";hint:browser.desk.starred?"Убрать из избранного":"Добавить в избранное";onClicked:browser.desk.toggleFavorite(browser.desk.path)}
            }
        }
        FlatButton {glyph:"forward";hint:"Открыть раздел";visible:address.text!==browser.desk.path;onClicked:browser.desk.open(address.text)}
    }
    RowLayout {
        Layout.fillWidth:true;spacing:7
        FlatButton {glyph:"sidebar";hint:browser.treeVisible?"Скрыть дерево":"Показать дерево";selected:browser.treeVisible;onClicked:browser.treeVisible=!browser.treeVisible}
        Field {
            id:filter; objectName:"registry-search";Layout.fillWidth:true;Layout.minimumWidth:105
            leftPadding:36;rightPadding:32;placeholderText:browser.desk.compact?"Поиск в ветке":"Искать разделы, имена и данные в этой ветке"
            Accessible.name:"Поиск в текущей ветке"
            onTextChanged:browser.desk.term=text
            onAccepted:browser.desk.search()
            Keys.onEscapePressed:function(e){browser.desk.clearSearch();e.accepted=true}
            Glyph {name:"find";ink:browser.app.muted;width:17;height:17;x:11;anchors.verticalCenter:parent.verticalCenter}
            FlatButton {visible:!!filter.text || browser.desk.isSearch;anchors.right:parent.right;anchors.rightMargin:2;anchors.verticalCenter:parent.verticalCenter;height:31;width:31;glyph:"close";hint:"Закрыть поиск";subtle:true;onClicked:browser.desk.clearSearch()}
        }
        FlatButton {objectName:"reg-find";text:"Найти";enabled:!!filter.text.trim()&&!browser.desk.loading;onClicked:browser.desk.search()}
        FlatButton {objectName:"reg-add";glyph:"plus";text:browser.desk.compact?"Создать":"Новый параметр";hint:"Создать параметр в этом разделе";primary:true;visible:!browser.desk.isSearch;enabled:!!browser.desk.branchData.can_write&&!browser.desk.loading;onClicked:browser.desk.createValue()}
        FlatButton {objectName:"reg-edit";glyph:"edit";text:browser.available>960?"Изменить":"";hint:"Изменить выбранный параметр  ·  Enter";visible:!browser.desk.isSearch;enabled:browser.desk.allowEdit;onClicked:editorStart()}
        FlatButton {objectName:"reg-remove";glyph:"trash";hint:"Удалить параметр  ·  Delete";danger:true;visible:!browser.desk.isSearch;enabled:browser.desk.allowEdit;onClicked:browser.desk.deleteValue()}
        FlatButton {glyph:"back";text:"К разделу";visible:browser.desk.isSearch;onClicked:browser.desk.clearSearch()}
    }
    function editorStart(){if(desk.allowEdit)desk.follow(desk.selected)}
    RowLayout {
        Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;spacing:11
        Rectangle {
            visible:browser.treeVisible
            Layout.preferredWidth:Math.round(Math.min(330,Math.max(197,browser.available*.295)))
            Layout.fillHeight:true;Layout.minimumHeight:0
            color:browser.app.field;radius:9;border.color:browser.app.divider
            ColumnLayout {
                anchors.fill:parent;anchors.margins:6;spacing:4
                RowLayout {
                    Layout.fillWidth:true;Layout.preferredHeight:31;Layout.leftMargin:8;Layout.rightMargin:6
                    UiText {text:"Разделы";font.weight:Font.DemiBold;font.pixelSize:13;Layout.fillWidth:true}
                    UiText {text:browser.app.number(browser.desk.branchData.children||0)+" внутри";font.pixelSize:12;color:browser.app.faint}
                }
                Rectangle {Layout.fillWidth:true;implicitHeight:1;color:browser.app.divider}
                ListView {
                    id:tree;objectName:"registry-tree";Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0
                    model:browser.branches;clip:true;reuseItems:true;activeFocusOnTab:true
                    boundsBehavior:Flickable.StopAtBounds;maximumFlickVelocity:6500;flickDeceleration:2200
                    ScrollBar.vertical:Rail{}
                    WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){browser.app.wheelScroll(tree,e.angleDelta.y);e.accepted=true}}
                    Keys.onPressed:function(e){
                        if(e.key===Qt.Key_Left){browser.desk.up();e.accepted=true}
                        else if(e.key===Qt.Key_Enter || e.key===Qt.Key_Return || e.key===Qt.Key_Right){browser.navigate(browser.branches[currentIndex]);e.accepted=true}
                    }
                    delegate:AbstractButton {
                        id:node
                        required property int index
                        required property var modelData
                        objectName:"reg-key-"+index
                        width:tree.width-8;height:browser.app.preferences.compact?28:34
                        hoverEnabled:true;Accessible.name:modelData.path;focusPolicy:Qt.NoFocus
                        onClicked:{tree.forceActiveFocus();tree.currentIndex=index;browser.navigate(modelData)}
                        ToolTip.visible:hovered;ToolTip.delay:680;ToolTip.text:modelData.path
                        background:Rectangle {
                            color:node.modelData.chosen?browser.app.selectionFill:node.hovered?browser.app.hover:"transparent";radius:5
                            border.width:tree.activeFocus&&tree.currentIndex===node.index?1:0;border.color:browser.app.focusRing
                        }
                        contentItem:RowLayout {
                            spacing:5
                            Item {Layout.preferredWidth:Math.min(node.modelData.depth*14,tree.width*.32)}
                            Glyph {name:node.modelData.expanded?"chevron":"right";ink:node.modelData.chosen?browser.app.accent:browser.app.faint;implicitWidth:13;implicitHeight:13}
                            Glyph {name:node.modelData.depth===0?"registry":"folder";ink:node.modelData.chosen?browser.app.accent:node.modelData.depth===0?browser.app.blue:browser.app.warn;implicitWidth:16;implicitHeight:16}
                            UiText {Layout.fillWidth:true;Layout.minimumWidth:0;Layout.rightMargin:4;elide:Text.ElideMiddle;text:node.modelData.name;font.pixelSize:13;font.weight:node.modelData.chosen?Font.DemiBold:Font.Normal;color:node.modelData.chosen?browser.app.accent:browser.app.ink}
                        }
                    }
                }
            }
        }
        ColumnLayout {
            Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumWidth:0;Layout.minimumHeight:0;spacing:8
            RowLayout {
                Layout.fillWidth:true
                UiText {Layout.fillWidth:true;Layout.minimumWidth:0;text:browser.desk.isSearch?"Результаты поиска":browser.desk.lastName(browser.desk.path);font.pixelSize:16;font.weight:Font.DemiBold;elide:Text.ElideMiddle}
                UiText {text:browser.desk.isSearch?"Найдено · "+browser.desk.shown.length:"Параметры · "+browser.desk.shown.length;color:browser.app.muted;font.pixelSize:12}
            }
            UiText {
                Layout.fillWidth:true;Layout.minimumWidth:0;visible:!!text;font.pixelSize:12;color:browser.app.warn
                text:(browser.active.truncated?"Показана часть данных. Уточните ветку. ":"")+(browser.active.skipped?"Недоступно · "+browser.active.skipped:"")
            }
            Rectangle {
                Layout.fillWidth:true;implicitHeight:32;radius:5;color:browser.app.field
                RowLayout {
                    anchors.fill:parent;anchors.leftMargin:11;anchors.rightMargin:17;spacing:10
                    UiText {text:"Имя";Layout.preferredWidth:browser.columnWidth();font.pixelSize:12;color:browser.app.muted}
                    UiText {text:"Тип";Layout.preferredWidth:122;visible:results.width>=520;font.pixelSize:12;color:browser.app.muted}
                    UiText {text:browser.desk.isSearch?"Расположение":"Значение";Layout.fillWidth:true;font.pixelSize:12;color:browser.app.muted}
                }
            }
            Item {
                Layout.fillHeight:true;Layout.fillWidth:true;Layout.minimumHeight:0
                ListView {
                    id:results;objectName:"registry-values";anchors.fill:parent;model:browser.desk.shown
                    clip:true;reuseItems:true;activeFocusOnTab:true;currentIndex:-1
                    boundsBehavior:Flickable.StopAtBounds;maximumFlickVelocity:6500;flickDeceleration:2200
                    ScrollBar.vertical:Rail{}
                    WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){browser.app.wheelScroll(results,e.angleDelta.y);e.accepted=true}}
                    Keys.onPressed:function(e){
                        var r=browser.desk.shown[currentIndex]
                        if(!r)return
                        if(e.key===Qt.Key_Return || e.key===Qt.Key_Enter){browser.desk.follow(r);e.accepted=true}
                        else if(e.key===Qt.Key_Delete&&browser.desk.allowEdit && r.name===browser.desk.selected.name){browser.desk.deleteValue();e.accepted=true}
                        else if(e.matches(StandardKey.Copy)){browser.app.copyText(browser.desk.isSearch?r.path:browser.desk.selected?browser.desk.selected.text:r.text);e.accepted=true}
                    }
                    Keys.onReleased:function(e){
                        if((e.key===Qt.Key_Down||e.key===Qt.Key_Up) && currentIndex>=0)browser.desk.select(browser.desk.shown[currentIndex])
                    }
                    delegate:Rectangle {
                        id:line
                        required property var modelData
                        required property int index
                        readonly property var row:modelData
                        readonly property bool chosen:!!browser.desk.selected && browser.desk.selected.name===row.name &&
                            (!browser.desk.isSearch||browser.desk.selected.path===row.path)
                        objectName:"reg-value-"+index;width:results.width-7;height:browser.app.rowHeight
                        color:chosen?browser.app.selectionFill:hover.hovered?browser.app.hover:"transparent";radius:5
                        Accessible.role:Accessible.ListItem;Accessible.name:browser.desk.caption(row.name)+" "+row.type;Accessible.selected:chosen
                        Accessible.onPressAction:browser.showRow(row,index)
                        border.color:browser.app.focusRing;border.width:results.activeFocus&&results.currentIndex===index?1:0
                        RowLayout {
                            anchors.fill:parent;anchors.leftMargin:11;anchors.rightMargin:10;spacing:10
                            RowLayout {
                                Layout.preferredWidth:browser.columnWidth();Layout.maximumWidth:browser.columnWidth();Layout.minimumWidth:browser.columnWidth();spacing:7
                                Glyph {name:line.row.branch?"folder":line.row.kind===1||line.row.kind===2||line.row.kind===7?"text":"code";ink:line.row.branch?browser.app.warn:line.row.kind===1?browser.app.accent:browser.app.lavender;implicitWidth:16;implicitHeight:16}
                                UiText {text:browser.desk.caption(line.row.name);font.pixelSize:13;Layout.fillWidth:true;Layout.minimumWidth:0;elide:Text.ElideMiddle}
                            }
                            UiText {text:line.row.type;visible:results.width>=520;Layout.preferredWidth:122;Layout.maximumWidth:122;font.pixelSize:12;color:browser.app.muted}
                            UiText {text:browser.desk.isSearch?browser.desk.shortRoot(line.row.path):String(line.row.text||"").replace(/\n/g,"  ·  ")||"Пусто";Layout.fillWidth:true;Layout.minimumWidth:0;color:line.chosen?browser.app.ink:browser.app.muted;font.pixelSize:13;elide:Text.ElideMiddle}
                        }
                        Rectangle {height:1;width:parent.width;anchors.bottom:parent.bottom;color:browser.app.divider;visible:!line.chosen}
                        HoverHandler {id:hover}
                        ToolTip.visible:hover.hovered && !results.moving; ToolTip.delay:750
                        ToolTip.text:browser.desk.caption(row.name)+"   ·   "+row.type
                        MouseArea {anchors.fill:parent;onClicked:browser.showRow(line.row,line.index);onDoubleClicked:browser.desk.follow(line.row)}
                    }
                }
                Column {
                    anchors.centerIn:parent;spacing:6;width:parent.width;visible:!results.count
                    Glyph {anchors.horizontalCenter:parent.horizontalCenter;visible:parent.parent.height>98;name:browser.desk.isSearch?"find":"registry";ink:browser.app.muted;width:26;height:26}
                    UiText {width:parent.width;horizontalAlignment:Text.AlignHCenter;text:browser.desk.loading?"Читаем раздел…":browser.desk.isSearch?"Совпадений нет":"В разделе нет параметров";font.pixelSize:15;font.weight:Font.DemiBold}
                    UiText {visible:parent.parent.height>100;width:parent.width;horizontalAlignment:Text.AlignHCenter;text:browser.desk.isSearch?"Измените запрос или выберите другую ветку":"Выберите подраздел в дереве слева";font.pixelSize:13;color:browser.app.muted}
                }
            }
            Rectangle {
                id:details
                visible:!!browser.desk.selected
                readonly property var item:browser.desk.selected||({})
                Layout.fillWidth:true;Layout.preferredHeight:browser.desk.shortView?75:117;Layout.minimumHeight:55
                color:browser.app.field;radius:8;border.color:browser.app.divider
                ColumnLayout {
                    anchors.fill:parent;anchors.leftMargin:12;anchors.rightMargin:6;anchors.topMargin:4;anchors.bottomMargin:7;spacing:2
                    RowLayout {
                        Layout.fillWidth:true;spacing:7
                        UiText {Layout.fillWidth:true;Layout.minimumWidth:0;text:browser.desk.caption(details.item.name);font.weight:Font.DemiBold;font.pixelSize:13}
                        UiText {text:(details.item.type||"")+(details.item.size!==undefined?"   ·   "+browser.app.bytes(details.item.size):"");color:browser.app.muted;font.pixelSize:12}
                        FlatButton {glyph:browser.desk.isSearch?"forward":"copy";hint:browser.desk.isSearch?"Перейти к совпадению":"Копировать значение";subtle:true;height:30;width:30;enabled:!browser.desk.loading;onClicked:browser.desk.isSearch?browser.desk.follow(details.item):browser.app.copyText(details.item.text)}
                    }
                    Flickable {
                        id:ds;Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;clip:true;contentWidth:width;contentHeight:full.implicitHeight
                        boundsBehavior:Flickable.StopAtBounds;ScrollBar.vertical:Rail{}
                        WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){browser.app.wheelScroll(ds,e.angleDelta.y);e.accepted=true}}
                        TextEdit {
                            id:full;readOnly:true;selectByMouse:true;wrapMode:TextEdit.WrapAnywhere;textFormat:TextEdit.PlainText
                            width:ds.width-11;color:browser.app.muted;font.family:"Consolas";font.pixelSize:13
                            text:!browser.desk.selected?"":browser.desk.isSearch && details.item.branch?details.item.path:
                                 (browser.desk.isSearch?(details.item.path||"")+"\n":"")+(details.item.text||"Пустое значение")
                            onTextChanged:ds.contentY=0
                        }
                    }
                }
            }
        }
    }
}
