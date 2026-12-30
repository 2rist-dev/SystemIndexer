import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: page
    required property var desk
    readonly property var app:desk.app
    readonly property bool history:desk.tab===2
    readonly property var rows:history?desk.archive:desk.excluded
    spacing:12
    RowLayout {
        Layout.fillWidth:true;spacing:10
        Glyph {name:page.history?"history":"block";ink:page.app.accent}
        UiText {
            Layout.fillWidth:true; font.pixelSize:17; font.weight:Font.DemiBold
            text:page.history?"История операций":"Защищённые пути"
        }
        FlatButton { glyph:"folder";text:"К файлам";onClicked:page.desk.change(1) }
    }
    UiText {
        Layout.fillWidth:true;color:page.app.muted;wrapMode:Text.WordWrap
        text:page.history?"Откройте операцию, чтобы вернуть файлы или освободить место на диске. Восстановление не заменяет существующие файлы.":
            "Cleaner пропускает эти файлы и папки при проверке. Они по-прежнему доступны в поиске."
    }
    Rectangle {Layout.fillWidth:true;color:page.app.divider;implicitHeight:1}
    ListView {
        id: list
        clip:true; Layout.fillWidth:true; Layout.fillHeight:true;Layout.minimumHeight:0
        model:page.visible?page.rows:[]
        boundsBehavior:Flickable.StopAtBounds;maximumFlickVelocity:6500;flickDeceleration:1900
        ScrollBar.vertical:Rail{}
        WheelHandler {target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(e){page.app.wheelScroll(list,e.angleDelta.y);e.accepted=true}}
        delegate: Rectangle {
            id: row
            width:Math.max(0,list.width-10);height:66
            required property int index
            required property var modelData
            readonly property var r:modelData
            readonly property bool operation: page.history && r.action==="quarantine"
            readonly property bool excluded:page.history&&r.action==="exclude"
            readonly property string title: !page.history?String(r) : r.error?"Журнал недоступен":operation?"Карантин":excluded?"Исключения добавлены":"Исключения сняты"
            color:pointer.containsMouse?page.app.hover:"transparent";radius:7
            MouseArea {
                id:pointer;anchors.fill:parent;hoverEnabled:true
                ToolTip.visible:containsMouse;ToolTip.delay:550
                ToolTip.text:page.history?row.r.error||row.r.log_path||"":row.title
                onClicked:if(row.operation){page.desk.record=row.r;page.desk.reload()}else if(!page.history)page.app.copyText(row.title)
            }
            Rectangle { anchors.bottom:parent.bottom;height:1;width:parent.width;color:page.app.divider }
            RowLayout {
                anchors.fill:parent;anchors.leftMargin:5;anchors.rightMargin:9;spacing:14
                Glyph {name:row.operation?"shield":row.r.error?"alert":"block";ink:row.operation?page.app.accent:row.r.error?page.app.warn:page.app.muted}
                ColumnLayout {
                    Layout.fillWidth:true;Layout.minimumWidth:0;spacing:3
                    UiText { Layout.fillWidth:true;Layout.minimumWidth:0;text:row.title;elide:Text.ElideMiddle;font.weight:Font.DemiBold }
                    UiText {
                        Layout.fillWidth:true;Layout.minimumWidth:0; visible:page.history
                        text:row.r.error || (row.operation ? ("В карантине "+row.r.quarantined+"   ·   Возвращено "+row.r.restored+"   ·   Удалено "+row.r.purged + (row.r.skipped?"   ·   Пропущено "+row.r.skipped:"")):"Правила проверки изменены")
                        color:page.app.muted;font.pixelSize:12
                    }
                }
                UiText {visible:page.history; text:page.app.when(row.r.created_at);color:page.app.muted;font.pixelSize:13}
                FlatButton {
                    objectName:"cleaner-record-"+row.index
                    text:page.history?(row.operation?"Открыть":"Журнал"):"Убрать"
                    glyph:page.history?(row.operation?"right":"external"):"close"
                    enabled:!row.r.error&&!page.desk.loading
                    onClicked:{
                        if(row.operation){page.desk.record=row.r;page.desk.reload()}
                        else if(page.history)page.app.nativeOpen({path:row.r.log_path,kind:0})
                        else page.desk.inspect("cleaner_exclude",{paths:[row.title],remove:true})
                    }
                }
            }
        }
        Column {
            visible:!page.desk.loading&&!page.rows.length&&!page.desk.error
            anchors.centerIn:parent;spacing:10
            Glyph {name:page.history?"shield":"block";ink:page.app.muted;width:37;height:37;anchors.horizontalCenter:parent.horizontalCenter}
            UiText { text:page.history?"Карантин пуст":"Пока нет исключений";font.pixelSize:19;font.weight:Font.DemiBold;anchors.horizontalCenter:parent.horizontalCenter }
            UiText { text:page.history?"Здесь появится история действий Cleaner.":"На вкладке «Файлы» выберите объекты и нажмите «Исключить».";color:page.app.muted;anchors.horizontalCenter:parent.horizontalCenter }
        }
    }
    RowLayout {
        visible:page.desk.offset>0||!!page.desk.result.has_more
        Layout.alignment:Qt.AlignRight
        FlatButton {text:"Назад";glyph:"left";enabled:page.desk.offset>0;onClicked:{page.desk.offset=Math.max(0,page.desk.offset-page.desk.pageSize);page.desk.reload()}}
        FlatButton {text:"Далее";glyph:"right";enabled:!!page.desk.result.has_more;onClicked:{page.desk.offset+=page.desk.pageSize;page.desk.reload()}}
    }
}
