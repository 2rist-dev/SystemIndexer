
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Flickable {
    id:pane
    required property var app
    readonly property var prefs:app.preferences
    readonly property bool diagnostics:app.mode==="diagnostics"
    readonly property bool settings:app.mode==="settings"
    readonly property bool mcp:app.mode==="mcp"
    property bool fullAccess:true
    property bool codex:true
    clip:true
    contentWidth:width
    contentHeight:form.implicitHeight+app.margin*2
    maximumFlickVelocity:6500
    flickDeceleration:2200
    boundsBehavior:Flickable.StopAtBounds
    ScrollBar.vertical:Rail{}
    WheelHandler { target:null; acceptedDevices:PointerDevice.Mouse; onWheel:function(event){pane.app.wheelScroll(pane,event.angleDelta.y);event.accepted=true} }
    onVisibleChanged:if(visible)contentY=0
    onSettingsChanged:contentY=0
    onMcpChanged:contentY=0

    function configuration(){
        var exe=app.setupInfo.exe||"system-indexer.exe"
        var args=["mcp",app.database]
        if(fullAccess)args=args.concat(["--full-access","--watch"])
        if(codex)return "[mcp_servers.system_indexer]\ncommand = "+JSON.stringify(exe)+"\nargs = "+JSON.stringify(args)+"\nstartup_timeout_sec = 15\ntool_timeout_sec = 120"
        return JSON.stringify({mcpServers:{system_indexer:{command:exe,args:args}}},null,2)
    }

    component Rule:Rectangle {Layout.fillWidth:true;implicitHeight:1;color:pane.app.divider}
    component Line:RowLayout {
        id:line
        property string label
        property string description:""
        Layout.fillWidth:true
        Layout.minimumHeight:48
        spacing:20
        ColumnLayout {
            spacing:4
            Layout.fillWidth:true;Layout.minimumWidth:0
            UiText {Layout.fillWidth:true;text:line.label;font.weight:Font.DemiBold;font.pixelSize:15}
            UiText {Layout.fillWidth:true;visible:!!text;text:line.description;color:pane.app.muted;font.pixelSize:13;wrapMode:Text.Wrap}
        }
    }
    ColumnLayout {
        id:form
        x:pane.app.margin;y:21
        width:Math.min(950,pane.width-2*pane.app.margin)
        spacing:14
        UiText {text:pane.app.currentTitle;font.pixelSize:24;font.weight:Font.DemiBold;font.letterSpacing:-0.4;Layout.bottomMargin:5}
        Line {
            visible:pane.settings
            label:"Тема"
            description:"Цвета окна, списков и элементов управления"
            FlatButton {objectName:"light-theme";text:"Светлая";glyph:"sun";selected:!pane.app.dark;onClicked:pane.prefs.dark=false}
            FlatButton {objectName:"dark-theme";text:"Тёмная";glyph:"moon";selected:pane.app.dark;onClicked:pane.prefs.dark=true}
        }
        Rule {visible:pane.settings}
        Line {
            visible:pane.settings
            label:"Компактные строки"
            description:"Уменьшает высоту строк в таблицах"
            Toggle {objectName:"compact-mode";Accessible.name:"Компактные строки";checked:pane.prefs.compact;onToggled:pane.prefs.compact=checked}
        }
        Rule {visible:pane.settings}
        Line {
            visible:pane.settings
            label:"Папки сверху"
            description:"Учитывается при сортировке в проводнике"
            Toggle {objectName:"folders-first";Accessible.name:"Папки сверху";checked:pane.prefs.foldersFirst;onToggled:pane.prefs.foldersFirst=checked}
        }
        Rule {visible:pane.settings}
        Line {
            visible:pane.settings
            label:"Строк на странице"
            description:"От 25 до 1 000. В списке одновременно хранится до 1 200 записей."
            Field {
                objectName:"page-size"
                Layout.preferredWidth:117
                validator:IntValidator{bottom:25;top:1000}
                text:String(pane.app.pageSize);Accessible.name:"Размер страницы"
                onEditingFinished:{pane.prefs.pageSize=Math.max(25,Math.min(1000,Number(text)||200));text=String(pane.app.pageSize)}
            }
        }
        Rule {visible:pane.settings}
        Line {
            visible:pane.settings
            label:"Сканирование и отслеживание"
            description:pane.app.activity
            FlatButton {text:"Настроить";glyph:"scan";onClicked:pane.app.go("scan")}
        }
        Rule {visible:pane.settings}
        Line {
            visible:pane.settings
            label:"Оставлять в фоне"
            description:"Закрытое окно можно вернуть через значок у часов. Там же доступны пауза и выход."
            Toggle {objectName:"background-toggle";Accessible.name:"Оставлять в фоне";checked:pane.app.trayReady;onToggled:pane.app.setTray(checked)}
        }
        Rule {visible:pane.settings}
        Line {
            visible:pane.settings
            label:"Запуск при входе в Windows"
            description:pane.app.startupState===-2 ? "Автозапуск уже занимает другая установка." :
                pane.app.trayReady ? "При наличии индекса приложение запустится в фоне." : "При входе откроется окно приложения."
            Toggle {objectName:"startup-toggle";Accessible.name:"Запуск при входе в Windows";enabled:pane.app.startupState>=0
                checked:pane.app.startupState===1;onToggled:pane.app.setStartup(checked)}
        }
        Line {
            visible:pane.diagnostics
            label:"База SQLite"
            description:pane.app.hasDb ? "Схема "+(pane.app.summary.schema_version===undefined?"…":pane.app.summary.schema_version)+
                "   ·   "+(pane.app.summary.fts5?"Быстрый поиск FTS5":"Подготовка быстрого поиска") : "Нет индекса"
            FlatButton {
                objectName:"check-db";glyph:"check";text:"Проверить"
                enabled:pane.app.hasDb&&!pane.app.busy
                onClicked:{pane.app.message="";pane.app.request(false,false,"diagnostics")}
            }
            FlatButton {
                objectName:"optimize";text:"Оптимизировать"
                enabled:pane.app.hasDb&&!pane.app.busy&&!pane.app.indexBusy
                onClicked:pane.app.request(false,false,"optimize")
            }
        }
        UiText {visible:pane.diagnostics&&!!text;Layout.fillWidth:true;wrapMode:Text.WordWrap;text:pane.app.busy?"Проверка базы…":pane.app.message;color:pane.app.accent}
        Rule {visible:pane.diagnostics}
        Line {
            visible:pane.diagnostics
            label:"Недоступные пути"
            description:"Права или ошибки чтения ограничили охват индекса."
            UiText {text:pane.app.number(pane.app.totals.errors);color:pane.app.totals.errors?pane.app.warn:pane.app.muted}
            FlatButton {objectName:"errors";text:"Показать";enabled:pane.app.hasDb;onClicked:pane.app.go("errors")}
        }
        Rule {visible:pane.diagnostics}
        UiText {visible:pane.diagnostics;text:"Место на дисках";font.pixelSize:16;font.weight:Font.DemiBold}
        UiText {visible:pane.diagnostics;text:"Одинаковые идентификаторы файлов на одном томе учтены один раз. Данные о выделенном месте могут быть неполными.";wrapMode:Text.WordWrap;color:pane.app.muted;font.pixelSize:13;Layout.fillWidth:true}
        RowLayout {
            visible:pane.diagnostics;Layout.fillWidth:true;spacing:14
            UiText {text:"Диск или папка";Layout.fillWidth:true;color:pane.app.muted;font.pixelSize:12}
            UiText {text:"Логический размер";Layout.preferredWidth:138;horizontalAlignment:Text.AlignRight;color:pane.app.muted;font.pixelSize:12}
            UiText {text:"Выделено";Layout.preferredWidth:115;horizontalAlignment:Text.AlignRight;color:pane.app.muted;font.pixelSize:12}
            UiText {text:"Нет данных";Layout.preferredWidth:115;horizontalAlignment:Text.AlignRight;color:pane.app.muted;font.pixelSize:12}
        }
        Repeater {
            model:pane.diagnostics?pane.app.summary.rows||[]:[]
            delegate:RowLayout {
                required property var modelData
                Layout.fillWidth:true;spacing:14
                UiText {text:modelData.name;Layout.fillWidth:true;elide:Text.ElideMiddle}
                UiText {text:pane.app.bytes(modelData.bytes);Layout.preferredWidth:138;horizontalAlignment:Text.AlignRight}
                UiText {text:pane.app.bytes(modelData.allocated_known);Layout.preferredWidth:115;horizontalAlignment:Text.AlignRight}
                UiText {text:modelData.unknown===undefined?"—":pane.app.number(modelData.unknown);Layout.preferredWidth:115;horizontalAlignment:Text.AlignRight}
            }
        }
        Line {
            visible:pane.mcp
            label:"Локальный сервер MCP"
            description:"Поиск, свойства, папки, статистика, журнал изменений и запросы SQL. Клиент запускает сервер при подключении."
        }
        Rule {visible:pane.mcp}
        Line {
            visible:pane.mcp
            label:"Формат конфигурации"
            description:"Скопируйте настройки в ваш клиент."
            FlatButton {objectName:"codex-format";text:"Codex";selected:pane.codex;onClicked:pane.codex=true}
            FlatButton {objectName:"json-format";text:"JSON";selected:!pane.codex;onClicked:pane.codex=false}
        }
        Line {
            visible:pane.mcp
            label:"Полный доступ к базе в конфигурации"
            description:pane.fullAccess?"ИИ сможет изменять данные и схему, делать резервные копии и обновлять индекс.":"Только поиск, просмотр и SQL на чтение."
            Toggle {objectName:"mcp-access";Accessible.name:"Полный доступ к базе";checked:pane.fullAccess;onToggled:pane.fullAccess=checked}
        }
        Rectangle {
            visible:pane.mcp;Layout.fillWidth:true
            implicitHeight:code.implicitHeight+32
            color:pane.app.field;radius:8;border.color:pane.app.divider
            TextEdit {
                id:code
                objectName:"mcp-text"
                x:16;y:16
                text:pane.configuration()
                readOnly:true;selectByMouse:true
                font.family:"Consolas";font.pixelSize:14;color:pane.app.ink
                selectionColor:pane.app.selectText;selectedTextColor:"white"
                textFormat:TextEdit.PlainText
                width:parent.width-32
                wrapMode:TextEdit.WrapAnywhere
            }
        }
        RowLayout {
            visible:pane.mcp;Layout.fillWidth:true;spacing:14
            UiText {
                Layout.fillWidth:true;Layout.minimumWidth:0
                text:"Это генератор настроек. Переключатель меняет только текст выше."
                font.pixelSize:13;wrapMode:Text.WordWrap;color:pane.app.muted
            }
            FlatButton {objectName:"copy-config";text:"Скопировать";glyph:"copy";primary:true;onClicked:pane.app.copyText(code.text)}
        }
        Rule{}
        Line {
            label:"Расположение индекса"
            description:pane.app.database
            FlatButton {objectName:"copy-db-path";hint:"Копировать путь к базе";glyph:"copy";onClicked:pane.app.copyText(pane.app.database)}
            FlatButton {glyph:"external";text:"Открыть папку";onClicked:pane.app.nativeOpen({path:pane.app.setupInfo.data,kind:1})}
        }
        UiText {text:"SystemIndexer  "+pane.app.versionText;color:pane.app.faint;font.pixelSize:12}
    }
}
