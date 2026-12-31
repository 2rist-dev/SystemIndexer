import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Flickable {
    id: page
    required property var desk
    readonly property var app:desk.app
    readonly property var metrics:desk.metrics
    contentWidth:width;contentHeight:body.implicitHeight
    clip:true;boundsBehavior:Flickable.StopAtBounds;maximumFlickVelocity:6500;flickDeceleration:1800
    ScrollBar.vertical:Rail{}
    WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){page.app.wheelScroll(page,e.angleDelta.y);e.accepted=true}}
    component ActionRow: RowLayout {
        id: item
        required property string label
        required property string info
        required property string glyph
        Layout.fillWidth:true;Layout.minimumWidth:0
        spacing:14
        Rectangle {
            implicitWidth:40;implicitHeight:40;radius:10;color:page.app.control
            Glyph {anchors.centerIn:parent;visible:item.y+item.height/2>=page.contentY+10 && item.y+item.height/2<=page.contentY+page.height-10;name:item.glyph;ink:page.app.accent}
        }
        ColumnLayout {
            Layout.fillWidth:true;Layout.minimumWidth:0;spacing:5
            UiText {text:item.label;Layout.fillWidth:true;font.pixelSize:15;font.weight:Font.DemiBold}
            UiText {text:item.info;color:page.app.muted;Layout.fillWidth:true;wrapMode:Text.Wrap;font.pixelSize:13;lineHeight:1.1}
        }
    }
    component Line: Rectangle {Layout.fillWidth:true;implicitHeight:1;color:page.app.divider}
    ColumnLayout {
        id: body;width:Math.max(0,page.width-14)
        spacing:19
        UiText {Layout.topMargin:6;text:"Память приложения";font.pixelSize:19;font.weight:Font.DemiBold}
        ActionRow {
            label:"В памяти  ·  "+page.app.bytes(page.desk.memoryUsed,1);glyph:"chip"
            info:"Очищает кэш интерфейса, карту и результаты анализа. Показано использование памяти процессом SystemIndexer. Объём освобождённой памяти зависит от Windows."
            FlatButton {objectName:"cleaner-trim";text:"Сбросить кэш";enabled:!page.desk.loading;onClicked:page.app.trimCaches()}
        }
        Line{}
        RowLayout {
            Layout.fillWidth:true
            UiText {text:"База индекса";font.pixelSize:19;font.weight:Font.DemiBold;Layout.fillWidth:true}
            UiText {text:"SQLite  ·  "+page.app.bytes(page.metrics.database_bytes,1)+"     WAL  ·  "+page.app.bytes(page.metrics.wal_bytes,1);color:page.app.muted}
        }
        ActionRow {
            label:"Обновить статистику";glyph:"database"
            info:"Оптимизирует поиск и переносит записанные изменения из журнала в основную базу. Файлы на дисках не меняются."
            FlatButton {
                objectName:"cleaner-optimize";text:"Оптимизировать";enabled:!page.desk.loading&&!page.app.indexBusy
                onClicked:page.desk.request("maintenance_run",{analyze:true,optimize:true,fts_optimize:!!page.metrics.fts5,wal_checkpoint:true})
            }
        }
        ActionRow {
            label:"Проверить целостность";glyph:"shield"
            info:"Сверяет таблицы и индексы. Проверка большой базы может занять несколько минут."
            FlatButton {objectName:"cleaner-verify";text:"Проверить";enabled:!page.desk.loading;onClicked:page.desk.request("maintenance_status",{deep:true})}
        }
        ActionRow {
            label:"Резервная копия";glyph:"copy"
            info:"Создаёт отдельный снимок текущей базы в папке рядом с индексом. Потребуется около "+page.app.bytes(page.metrics.database_bytes||0,1)+"."
            FlatButton {objectName:"cleaner-backup";text:"Создать копию";enabled:!page.desk.loading;onClicked:page.desk.request("maintenance_backup",{})}
        }
        ActionRow {
            visible:page.metrics.fts5===false
            label:"Восстановить поиск";glyph:"restore"
            info:"Поисковая таблица отсутствует. Перед её созданием программа сохранит резервную копию."
            FlatButton {objectName:"cleaner-rebuild";text:"Восстановить";enabled:!page.desk.loading&&!page.app.indexBusy;onClicked:page.desk.request("maintenance_run",{rebuild_search:true})}
        }
        Line{}
        RowLayout {
            Layout.fillWidth:true
            UiText {Layout.fillWidth:true;Layout.minimumWidth:0;elide:Text.ElideMiddle;text:page.app.database;color:page.app.muted;font.pixelSize:13}
            FlatButton {glyph:"external";text:"Открыть папку";onClicked:page.app.nativeOpen({path:page.app.setupInfo.data,kind:1})}
        }
    }
}
