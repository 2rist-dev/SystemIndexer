import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

ColumnLayout {
    id: page
    required property var desk
    readonly property var app: desk.app
    readonly property bool history: desk.tab===2
    readonly property bool listHistory: history&&!!desk.record
    readonly property bool review: desk.reviewing
    readonly property var rows: desk.displayRows
    readonly property var captions: ["Все категории","Временные файлы","Кэши приложений","Отчёты о сбоях","Журналы","Сборки и зависимости","Загрузки","Крупные файлы","Установщики","Корзина Windows","Пустые папки","Возможные дубликаты"]
    readonly property var groups: ["","temp","browser_cache","crash_dumps","logs","build_cache","downloads_old","large_old","installers","recycle_bin","empty_dirs","duplicates"]
    readonly property var states: ({quarantined:"В карантине",restored:"Восстановлен",purged:"Удалён",skipped:"Пропущен",pending:"Проверяется"})
    readonly property bool slim: width<835
    readonly property bool dangerous: desk.pending.name==="cleaner_purge"
    readonly property bool ok: !desk.loading&&!desk.writing&&!desk.error
    readonly property var chosen: desk.selection
    readonly property string actionText:dangerous?"Удалить навсегда":listHistory?"Восстановить":"В карантин"
    spacing:desk.shortWindow?5:11

    function detail(r){
        if(review)return r.eligible?(listHistory?(dangerous?"Будет удалён навсегда":"Вернётся в исходную папку"):(r.label+"  ·  Низкий риск")):r.blocked||"Файл пропущен"
        if(listHistory)return r.blocked||states[r.state]||""
        return r.reason||r.label||""
    }
    function next(delta){
        desk.offset=Math.max(0,desk.offset+delta*desk.pageSize)
        desk.reload()
    }
    onRowsChanged: if(visible)Qt.callLater(function(){list.positionViewAtBeginning()})
    Shortcut {sequence:"Ctrl+A";enabled:page.visible&&!page.review&&page.ok&&!page.desk.dialogOpen;onActivated:page.desk.selectPage()}
    RowLayout {
        visible:page.review||page.listHistory
        Layout.fillWidth:true
        spacing:10
        FlatButton {objectName:"cleaner-back";glyph:"back";hint:"Вернуться к списку";onClicked:page.desk.back();enabled:!page.desk.writing}
        ColumnLayout {
            Layout.fillWidth:true;Layout.minimumWidth:0;spacing:3
            UiText {
                Layout.fillWidth:true; font.pixelSize:17;font.weight:Font.DemiBold
                text: page.review ? (page.dangerous?"Безвозвратное удаление":page.listHistory?"Восстановление":"Предпросмотр") :
                    "Карантин  ·  "+page.app.when((page.desk.record||{}).created_at)
            }
            UiText {
                Layout.fillWidth:true; font.pixelSize:13;color:page.app.muted
                text: page.review ? (page.dangerous?"После удаления восстановление невозможно.":page.listHistory?"Совпадающие имена пропускаются.":"В карантине файлы по-прежнему занимают место.") :
                    "Для восстановления выберите файлы в карантине."
            }
        }
        UiText { visible:page.review; text:page.app.number(page.desk.review.eligible_count)+" из "+page.rows.length+" · "+page.app.bytes(page.desk.review.eligible_bytes||0,1); color:page.dangerous?page.app.bad:page.app.accent; font.weight:Font.DemiBold }
    }
    CleanerFilters { visible:!page.review&&!page.listHistory; desk:page.desk;Layout.fillWidth:true;Layout.maximumWidth:750 }
    RowLayout {
        visible:!page.listHistory&&!page.review; Layout.fillWidth:true;spacing:10
        Choice {
            id:categories
            objectName:"cleaner-category"
            Layout.preferredWidth:229; Layout.minimumWidth:152
            label:"Категория"
            model:page.captions
            currentIndex:Math.max(0,page.groups.indexOf(page.desk.category))
            displayText:page.desk.selectedGroups.length>1?"Категорий · "+page.desk.selectedGroups.length:page.captions[currentIndex]
            onActivated:function(i){page.desk.files(page.groups[i],i===0||[1,2,3].indexOf(i)!==-1?page.desk.eligibleOnly:false)}
        }
        Toggle {
            objectName:"cleaner-only"
            text:page.slim?"Для карантина":"Только кандидаты в карантин"
            checked:page.desk.eligibleOnly
            enabled:!page.desk.category||["temp","browser_cache","crash_dumps"].indexOf(page.desk.category)!==-1
            onToggled:{page.desk.eligibleOnly=checked;page.desk.offset=0;page.desk.reload()}
        }
        Item {Layout.fillWidth:true}
        UiText {
            Layout.minimumWidth:0; Layout.maximumWidth:page.slim?170:300
            text:page.app.number(page.desk.result.total_count)+" · "+page.app.bytes(page.desk.result.total_bytes,1)
            font.pixelSize:14;font.weight:Font.DemiBold
        }
    }
    RowLayout {
        visible:page.desk.category==="duplicates"&&!page.listHistory&&!page.review
        Layout.fillWidth:true
        UiText {Layout.fillWidth:true;wrapMode:Text.Wrap;color:page.app.warn;text:"Размер совпадает. Для подтверждения сравните содержимое.";font.pixelSize:13}
        FlatButton {text:"К дубликатам";glyph:"copy";onClicked:page.app.go("duplicate_candidates")}
    }
    Rectangle {
        Layout.fillWidth:true;implicitHeight:34; radius:6; color:page.app.control
        RowLayout {
            anchors.fill:parent;anchors.leftMargin:6;anchors.rightMargin:20;spacing:9
            SelectBox {
                objectName:"cleaner-select-page"
                visible:!page.review; enabled:page.rows.length>0 && page.ok
                checked:page.desk.chosen>0
                Accessible.name:checked?"Снять выделение":"Выбрать доступные на странице"
                onClicked:page.desk.selectPage()
            }
            UiText {Layout.fillWidth:true;Layout.minimumWidth:0; text:page.review?"  Файл и исходный путь":"Файл и путь";color:page.app.muted;font.pixelSize:12}
            UiText {Layout.preferredWidth:page.slim?120:168;text:page.listHistory||page.review?"Статус":"Категория";color:page.app.muted;font.pixelSize:12}
            UiText {Layout.preferredWidth:93;text:"Размер";horizontalAlignment:Text.AlignRight;color:page.app.muted;font.pixelSize:12}
            UiText {visible:!page.slim;Layout.preferredWidth:102;text:"Изменён";horizontalAlignment:Text.AlignRight;color:page.app.muted;font.pixelSize:12}
            Item { visible:!page.listHistory&&!page.review;implicitWidth:32 }
        }
    }
    ListView {
        id:list; objectName:"cleaner-list"
        Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;Layout.minimumWidth:0
        model:page.visible?page.rows:[]
        clip:true; boundsBehavior:Flickable.StopAtBounds
        maximumFlickVelocity:6500;flickDeceleration:1950; keyNavigationEnabled:true
        ScrollBar.vertical:Rail{}
        WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){page.app.wheelScroll(list,e.angleDelta.y);e.accepted=true}}
        Keys.onSpacePressed:function(e){if(currentItem&&currentItem.selectable)page.desk.toggle(currentItem.r);e.accepted=true}
        delegate: Rectangle {
            id: row
            required property int index
            required property var modelData
            property var r:modelData
            readonly property bool checked: !page.review && !!page.chosen[r.id]
            readonly property bool selectable:page.ok&&!page.review&&(!page.listHistory||r.state==="quarantined")
            readonly property bool ready:page.review?!!r.eligible:page.listHistory?r.state==="quarantined":r.action==="check"
            readonly property color tone:page.review?(r.eligible?(page.dangerous?page.app.bad:page.app.accent):page.app.warn):
                page.listHistory?(ready?page.app.blue:page.app.muted):ready?page.app.accent:page.app.muted
            width:Math.max(0,list.width-9)
            height:page.review?78:page.app.preferences.compact?48:57
            radius:6
            color:checked?page.app.selectionFill:mouse.containsMouse?page.app.hover:"transparent"
            border.width:list.activeFocus&&ListView.isCurrentItem?1:0;border.color:page.app.focusRing
            Accessible.role:Accessible.ListItem
            Accessible.name:r.name+" · "+r.path+" · "+page.detail(r)
            Accessible.selected:checked
            MouseArea {
                id:mouse;anchors.fill:parent;hoverEnabled:true
                acceptedButtons:Qt.LeftButton|Qt.RightButton
                onClicked:function(e){
                    list.currentIndex=row.index;list.forceActiveFocus()
                    if(e.button===Qt.RightButton)page.app.copyText(row.r.path)
                    else if(row.selectable)page.desk.toggle(row.r)
                }
                ToolTip.visible:containsMouse
                ToolTip.delay:650
                ToolTip.text:row.r.path+"\n"+page.detail(row.r)
            }
            Rectangle {anchors.bottom:parent.bottom; height:1;width:parent.width; color:page.app.divider;visible:!row.checked}
            RowLayout {
                anchors.fill:parent; anchors.leftMargin:6;anchors.rightMargin:11;spacing:9
                SelectBox {
                    objectName:"cleaner-select-"+row.index
                    visible:!page.review; checked:row.checked
                    enabled:row.selectable;Accessible.name:"Выбрать "+row.r.name
                    onClicked:page.desk.toggle(row.r)
                }
                Glyph {visible:!page.slim;name:page.app.typeIcon(row.r);ink:page.app.typeInk(row.r);implicitHeight:19;implicitWidth:19}
                ColumnLayout {
                    Layout.fillWidth:true;Layout.minimumWidth:0;spacing:2
                    UiText {Layout.fillWidth:true;Layout.minimumWidth:0; text:row.r.name||"";elide:Text.ElideMiddle;font.weight:Font.Medium;font.pixelSize:14}
                    UiText {Layout.fillWidth:true;Layout.minimumWidth:0; text:row.r.path||"";elide:Text.ElideMiddle;color:page.app.muted;font.pixelSize:12}
                    UiText {visible:page.review; Layout.fillWidth:true;Layout.minimumWidth:0;text:page.detail(row.r);color:row.tone;font.pixelSize:12}
                }
                UiText {
                    Layout.preferredWidth:page.slim?120:168
                    text: page.review ? (row.ready?"Проверен":"Пропущен") : page.listHistory ? page.states[row.r.state]||"" : row.r.label||""
                    color:row.tone;font.pixelSize:13
                }
                UiText {Layout.preferredWidth:93;text:page.app.bytes(row.r.bytes,1);horizontalAlignment:Text.AlignRight;font.pixelSize:13}
                UiText {visible:!page.slim;Layout.preferredWidth:102;text:page.app.when(row.r.mtime,"dd.MM.yyyy");horizontalAlignment:Text.AlignRight;font.pixelSize:13;color:page.app.muted}
                FlatButton {
                    visible:!page.listHistory&&!page.review;glyph:"external";hint:"Показать в Проводнике Windows"
                    implicitHeight:32;implicitWidth:32;subtle:true;onClicked:page.app.nativeOpen(row.r)
                }
            }
        }
        UiText {
            visible:!page.desk.loading&&!page.rows.length&&!page.desk.error;anchors.centerIn:parent
            text:page.listHistory?"В этой операции нет файлов.":"По выбранным условиям ничего не найдено."
            color:page.app.muted; font.pixelSize:15
        }
    }
    Rectangle {Layout.fillWidth:true;implicitHeight:1;color:page.app.divider}
    RowLayout {
        Layout.fillWidth:true;spacing:8
        UiText {
            Layout.fillWidth:true;Layout.minimumWidth:0;color:page.app.muted;font.pixelSize:13
            text:page.review?(page.desk.review.eligible_count?"Подтвердите только проверенные файлы":"Нет доступных файлов"):
                page.desk.chosen?"Выбрано "+page.desk.chosen+" · "+page.app.bytes(page.desk.selectedBytes,1):
                page.listHistory?"Отметьте файлы для действия":"Выберите файлы для проверки"
        }
        RowLayout {
            visible:!page.listHistory&&!page.review&&(page.desk.offset>0||!!page.desk.result.has_more)
            spacing:3
            FlatButton {glyph:"left";hint:"Предыдущая страница";enabled:page.desk.offset>0&&page.ok;onClicked:page.next(-1)}
            UiText {text:Math.floor(page.desk.offset/page.desk.pageSize)+1; font.pixelSize:12}
            FlatButton {glyph:"right";hint:"Следующая страница";enabled:!!page.desk.result.has_more&&page.ok;onClicked:page.next(1)}
        }
        FlatButton {
            objectName:"cleaner-exclude"
            visible:!page.listHistory&&!page.review
            text:page.slim&&page.desk.result.has_more?"":"Исключить";glyph:"block";hint:"Исключить из анализа"
            enabled:page.desk.chosen>0&&page.ok
            onClicked:page.desk.inspect("cleaner_exclude")
        }
        FlatButton {
            objectName:"cleaner-purge"
            visible:page.listHistory&&!page.review
            text:"Удалить навсегда";glyph:"trash";danger:true
            enabled:page.desk.chosen>0&&page.ok
            onClicked:page.desk.inspect("cleaner_purge")
        }
        FlatButton {
            objectName:"cleaner-review";visible:!page.review
            primary:true;text:page.listHistory?"Восстановить":"Предпросмотр";glyph:page.listHistory?"restore":"eye"
            enabled:page.desk.chosen>0&&page.ok
            onClicked:page.desk.inspect(page.listHistory?"cleaner_restore":"cleaner_apply")
        }
        FlatButton {visible:page.review;text:"Назад";onClicked:page.desk.back();enabled:!page.desk.writing}
        FlatButton {
            objectName:"cleaner-proceed";visible:page.review
            primary:!page.dangerous; danger:page.dangerous
            text:page.actionText;glyph:page.listHistory?(page.dangerous?"trash":"restore"):"shield"
            enabled:!!page.desk.review.eligible_count&&page.ok
            onClicked:page.desk.confirmPreview()
        }
    }
}
