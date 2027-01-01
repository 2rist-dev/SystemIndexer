
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Dialogs

Flickable {
    id:pane
    required property var app
    readonly property var prefs:app.preferences
    readonly property bool shortView:width<810
    readonly property var stats:app.state.stats || {}
    readonly property bool active:app.indexBusy
    readonly property bool locked:active && stats.phase==="publish"
    readonly property var selectedRoots:app.roots.split("\n").filter(function(s){return s.trim().length>0})
    readonly property var drives:app.setupInfo.drives||[]
    readonly property bool counting:app.firstRunSeconds>0
    property bool advanced:false
    clip:true
    contentWidth:width
    contentHeight:form.implicitHeight+app.margin*2
    maximumFlickVelocity:6500
    flickDeceleration:2200
    boundsBehavior:Flickable.StopAtBounds
    ScrollBar.vertical:Rail{}
    WheelHandler { target:null; acceptedDevices:PointerDevice.Mouse; onWheel:function(event){pane.app.wheelScroll(pane,event.angleDelta.y);event.accepted=true} }
    onVisibleChanged:if(visible)contentY=0
    function adminCommand(compareOnly) {
        function literal(s){return "'"+String(s).replace(/'/g,"''")+"'"}
        if(/[\u2018\u2019\u201a\u201b\u0000]/.test(String(app.setupInfo.exe)+app.exclusions)){
            app.tell("Символы пути требуют ручного ввода команды")
            return
        }
        var items=selectedRoots.map(function(x){return x.trim().replace(/[\\\/]+$/,"")})
        if(!items.length || items.some(function(x){return !/^[A-Za-z]:$/.test(x)})){
            app.tell("Выберите целые локальные диски, без отдельных папок")
            return
        }
        var args=items.map(literal)
        if(!compareOnly) {
            app.exclusions.split("\n").forEach(function(x){
                var v=x.trim()
                if(v) args.push("--exclude",literal(v))
            })
        }
        app.stopCountdown()
        app.copyText("& "+literal(app.setupInfo.exe)+(compareOnly?" compare ":" stage-mft ")+args.join(" "))
        app.tell("Команда для PowerShell скопирована")
    }
    function choose(root){
        app.stopCountdown()
        var next=selectedRoots.filter(function(x){return x.toLowerCase()!==root.toLowerCase()})
        if(next.length===selectedRoots.length)next.push(root)
        app.roots=next.join("\n")
    }
    component Divider:Rectangle {Layout.fillWidth:true;implicitHeight:1;color:pane.app.divider;Layout.topMargin:6;Layout.bottomMargin:6}
    component Hint:UiText {font.pixelSize:13;color:pane.app.muted;wrapMode:Text.WordWrap;Layout.fillWidth:true}
    component Section:UiText {font.pixelSize:16;font.weight:Font.DemiBold;Layout.fillWidth:true}
    component Area:ScrollView {
        id:a
        property alias value:edit.text
        property alias inputName:edit.objectName
        property string hint:""
        signal valueChangedByUser(string s)
        implicitHeight:80
        Layout.preferredHeight:80
        Layout.fillWidth:true
        clip:true
        padding:1
        ScrollBar.horizontal.policy:ScrollBar.AlwaysOff
        ScrollBar.vertical:Rail{}
        background: Rectangle {
            radius:7;color:pane.app.field
            border.color:edit.activeFocus?pane.app.accent:pane.app.dividerStrong
        }
        TextArea {
            id:edit
            topPadding:9;leftPadding:11;rightPadding:16;bottomPadding:9
            color:pane.app.ink;selectionColor:pane.app.selectText
            placeholderTextColor:pane.app.muted;selectedTextColor:"white"
            placeholderText:a.hint
            Accessible.name:a.hint
            wrapMode:TextEdit.WrapAnywhere
            selectByMouse:true
            background:Item{}
            onTextChanged:if(activeFocus)a.valueChangedByUser(text)
            onActiveFocusChanged:if(activeFocus)pane.app.stopCountdown()
            KeyNavigation.tab:nextItemInFocusChain()
        }
    }
    FolderDialog {
        id:folder
        property bool exclusion:false
        title:exclusion?"Исключить папку":"Добавить папку"
        onAccepted:{
            var path=pane.app.localPath(selectedFolder)
            if(exclusion){
                var list=pane.app.exclusions.split("\n").filter(function(x){return x.length>0})
                if(list.indexOf(path)<0)list.push(path)
                pane.app.exclusions=list.join("\n")
            }else if(pane.selectedRoots.indexOf(path)<0)pane.choose(path)
        }
    }
    ColumnLayout {
        id:form
        x:pane.app.margin;y:18
        width:pane.width-2*pane.app.margin;spacing:11
        RowLayout {
            Layout.fillWidth:true
            UiText {text:"Индексация";font.pixelSize:24;font.weight:Font.DemiBold;Layout.fillWidth:true}
            FlatButton {
                visible:pane.app.hasDb&&!pane.active
                text:"Проверить изменения"
                objectName:"sync-now"
                glyph:"refresh";primary:true
                onClicked:pane.app.runIndex("refresh")
            }
            FlatButton {
                visible:pane.app.hasDb&&!pane.active
                text:pane.shortView?"Сверить всё":"Сверить все папки"
                hint:"Проверить все папки, включая изменения вне журнала"
                objectName:"force-refresh"
                onClicked:pane.app.runIndex("full")
            }
        }
        Rectangle {
            visible:pane.active||pane.counting
            Layout.fillWidth:true
            implicitHeight:work.implicitHeight+28
            radius:8
            color:pane.app.control
            ColumnLayout {
                id:work
                anchors.fill:parent;anchors.margins:14
                spacing:8
                RowLayout {
                    Layout.fillWidth:true
                    Section {
                        text:pane.counting?"Начало через "+pane.app.firstRunSeconds+" с":
                            pane.app.paused?"Индексация приостановлена":pane.app.phaseText(pane.stats.phase)
                    }
                    FlatButton {
                        objectName:"pause"
                        visible:!pane.counting && !pane.locked
                        glyph:pane.app.paused?"play":"pause"
                        text:pane.app.paused?"Продолжить":"Пауза"
                        onClicked:pane.app.runIndex(pane.app.paused?"resume-control":"pause")
                    }
                    FlatButton {
                        objectName:"cancel"
                        visible:!pane.locked
                        text:pane.counting?"Выбрать вручную":"Отменить"
                        danger:!pane.counting
                        onClicked:{if(pane.counting)pane.app.stopCountdown();else pane.app.runIndex("cancel")}
                    }
                }
                Hint {
                    text:pane.counting?"Первая индексация охватит отмеченные локальные диски. Сохраняются имена, пути и свойства файлов.":
                        pane.app.number(pane.stats.files)+" файлов   ·   "+pane.app.number(pane.stats.visited)+" папок проверено   ·   "+
                        pane.app.bytes(pane.stats.bytes||0)+"   ·   "+pane.app.number(pane.stats.errors)+" ошибок"
                }
                ProgressBar {
                    visible:!pane.counting
                    Layout.fillWidth:true;Layout.preferredHeight:4
                    indeterminate:!pane.app.paused
                    implicitHeight:4
                    palette.highlight:pane.app.accent
                }
                Hint {visible:!!text && !pane.counting;text:pane.stats.current||"";wrapMode:Text.NoWrap;elide:Text.ElideMiddle}
            }
        }
        RowLayout {
            Layout.fillWidth:true
            ColumnLayout {
                spacing:3
                Section {text:"Автоматическое обновление"}
                Hint { text:pane.app.state.external?"Уведомления Windows обрабатывает другой процесс SystemIndexer.":
                    "Уведомления Windows · "+(pane.app.state.live_roots||0)+" из "+(pane.app.summary.rows||[]).length+" корней. Для сверки используются журнал USN или обход папок." }
            }
            Choice {
                objectName:"interval"
                label:"Интервал проверки журнала"
                enabled:pane.app.autoEnabled
                Layout.preferredWidth:112
                model:["1 с","3 с","5 с","10 с","30 с","1 мин","5 мин"]
                property var options:[1,3,5,10,30,60,300]
                currentIndex:Math.max(0,options.indexOf(pane.prefs.interval))
                onActivated:{pane.prefs.interval=options[currentIndex];pane.app.autoMode(true)}
            }
            Toggle {
                objectName:"auto-toggle";Accessible.name:"Автоматическое обновление"
                checked:pane.app.autoEnabled
                onToggled:pane.app.autoMode(checked)
            }
        }
        Hint {
            visible:!pane.active && !!pane.app.state.completed && !pane.app.state.external
            text:"Последняя проверка  "+pane.app.when(pane.app.state.completed,"dd.MM.yyyy  HH:mm:ss")+
                "   ·   USN: "+(pane.stats.journal||0)+"   ·   Полная сверка: "+(pane.stats.full||0)+"   ·   "+pane.app.number(pane.stats.elapsed_ms)+" мс"
        }
        Hint {
            visible:!!(pane.stats.fallback && pane.stats.fallback.length)
            text:visible?"Чтение по папкам. "+pane.stats.fallback.join(" · "):""
        }
        Hint {visible:!!pane.app.state.external;text:"Автообновление уже выполняет другой экземпляр SystemIndexer."}
        Timer {running:pane.visible && pane.app.hasDb; interval:3000; repeat:true
            onTriggered:if(!pane.app.summaryBusy)pane.app.loadSummary()}
        Repeater {
            model:pane.visible?(pane.app.summary.rows||[]):[]
            delegate:Rectangle {
                required property var modelData
                Layout.fillWidth:true; implicitHeight:driveInfo.implicitHeight+20
                radius:8;color:pane.app.control
                RowLayout {
                    id:driveInfo
                    anchors {left:parent.left;right:parent.right;verticalCenter:parent.verticalCenter;margins:14}
                    spacing:12
                    Rectangle {width:8;height:8;radius:4;color:modelData.delay_reason?pane.app.warn:pane.app.accent}
                    ColumnLayout {
                        Layout.fillWidth:true;Layout.minimumWidth:0;spacing:3
                        UiText {text:modelData.path;Layout.fillWidth:true;elide:Text.ElideMiddle;font.weight:Font.DemiBold}
                        Hint {text:(modelData.checked_at?"Сверка  "+pane.app.when(modelData.checked_at,"dd.MM  HH:mm:ss"):"Полная сверка ещё не подтверждена")+
                                   (modelData.updated_at?"   ·   Изменения  "+pane.app.when(modelData.updated_at,"dd.MM  HH:mm:ss"):"")+
                                   (modelData.pending?"   ·   В очереди  "+modelData.pending:"")}
                        Hint {visible:!!text;color:pane.app.warn;text:modelData.delay_reason||""}
                    }
                    FlatButton {objectName:"root-sync-"+modelData.volume;glyph:"refresh"
                        text:pane.shortView?"":"Сверить";hint:"Сверить только этот диск или папку"
                        enabled:!pane.active && !pane.app.fileBusy && ["unavailable","replaced"].indexOf(modelData.volume_state)<0
                        onClicked:pane.app.checkFolder(modelData.path)}
                }
            }
        }
        Hint {visible:!!pane.app.summary.queue_partial;text:"Очередь прочитана частично. Указано минимальное число запросов.";color:pane.app.warn}
        Divider{}
        RowLayout {
            Layout.fillWidth:true
            Section {text:"Диски и папки"}
            FlatButton {
                objectName:"add-folder"
                enabled:!pane.active
                glyph:"plus";text:"Добавить папку";subtle:true;foreground:pane.app.accent
                onClicked:{pane.app.stopCountdown();folder.exclusion=false;folder.open()}
            }
        }
        Flow {
            Layout.fillWidth:true;Layout.minimumWidth:0;spacing:7
            Repeater {
                model:pane.drives
                delegate:FlatButton {
                    required property var modelData
                    readonly property bool included:pane.selectedRoots.some(function(x){return x.toLowerCase()===modelData.name.toLowerCase()})
                    text:modelData.name;glyph:included?"check":"drive"
                    selected:included
                    objectName:"drive-"+text.slice(0,1)
                    Accessible.checkable:true;Accessible.checked:included
                    enabled:!pane.active;onClicked:pane.choose(modelData.name)
                }
            }
        }
        Area {
            inputName:"roots"
            hint:"Абсолютные пути, по одному на строку"
            value:pane.app.roots
            enabled:!pane.active
            onValueChangedByUser:function(s){pane.app.roots=s}
        }
        RowLayout {
            Layout.fillWidth:true
            UiText {text:"Исключённые пути";Layout.fillWidth:true;font.weight:Font.DemiBold}
            FlatButton {
                text:"Исключить папку";glyph:"plus";subtle:true;enabled:!pane.active
                onClicked:{pane.app.stopCountdown();folder.exclusion=true;folder.open()}
            }
        }
        Area {
            inputName:"exclude"
            hint:"Необязательно. Введите пути к файлам или папкам"
            value:pane.app.exclusions;enabled:!pane.active
            Layout.preferredHeight:65
            onValueChangedByUser:function(s){pane.app.exclusions=s}
        }
        Hint {text:"Изменения списка применяются при новой индексации. Папка данных приложения исключается автоматически."}
        RowLayout {
            Layout.fillWidth:true
            FlatButton {
                text:"Параметры сканирования"
                objectName:"advanced"
                glyph:pane.advanced?"chevron":"right";subtle:true
                onClicked:{pane.advanced=!pane.advanced;pane.app.stopCountdown()}
            }
            Item {Layout.fillWidth:true}
            FlatButton {
                visible:pane.app.hasCheckpoint
                text:"Продолжить"
                hint:"Продолжить с сохранённой контрольной точки"
                objectName:"resume-scan"
                enabled:!pane.active
                primary:true;glyph:"play"
                onClicked:pane.app.runIndex("resume")
            }
            FlatButton {
                objectName:"start-scan"
                glyph:"scan";primary:!pane.app.hasDb
                text:pane.app.hasDb?"Перестроить индекс":"Создать индекс"
                visible:!pane.app.hasCheckpoint
                enabled:!pane.active && !!pane.selectedRoots.length
                onClicked:pane.app.confirmScan()
            }
        }
        Hint {visible:pane.app.hasCheckpoint&&!pane.active;text:"Найдена контрольная точка. Продолжите индексацию с прежними исключениями. Для другого набора папок сохраните файл index.checkpoint.sqlite отдельно."}
        RowLayout {
            visible:pane.advanced;spacing:10
            UiText{text:"Накопитель"}
            Choice {
                objectName:"drive-profile"
                label:"Профиль накопителя"
                property var keys:["auto","ssd","hdd","network","manual"]
                model:["Авто","SSD","HDD","Сеть","Вручную"]
                currentIndex:Math.max(0,keys.indexOf(pane.prefs.driveProfile))
                enabled:!pane.active
                onActivated:function(i){pane.prefs.driveProfile=keys[i];pane.app.autoMode(pane.app.autoEnabled)}
            }
            UiText{text:"Чтение";Layout.leftMargin:14}
            Choice {
                objectName:"scan-engine"
                Layout.preferredWidth:172
                label:"Способ чтения"
                property var keys:["auto","directory","mft"]
                model:["Авто","По папкам","MFT · NTFS"]
                currentIndex:Math.max(0,keys.indexOf(pane.prefs.scanEngine))
                enabled:!pane.active
                onActivated:function(i){pane.prefs.scanEngine=keys[i];pane.app.autoMode(pane.app.autoEnabled)}
            }
        }
        Hint {visible:pane.advanced;text:(pane.app.setupInfo.elevated?"Процесс с правами администратора. ":"Обычные права. ")+
            "Для MFT нужен доступ к целому тому NTFS. Если чтение недоступно, сканирование продолжится по папкам."}
        ColumnLayout {
            visible:pane.advanced && pane.prefs.scanEngine==="mft"
            Layout.fillWidth:true
            Hint {text:"Для отдельного запуска закройте приложение после копирования команды. Выполните её в PowerShell от имени администратора. Сравнение создаёт две временные базы. Сканирование готовит новый индекс выбранных дисков для кнопки «Продолжить»."}
            RowLayout {
                FlatButton {objectName:"copy-compare";text:"Скопировать сравнение";enabled:!pane.active;onClicked:pane.adminCommand(true)}
                FlatButton {objectName:"copy-stage";text:"Скопировать сканирование";enabled:!pane.active && !pane.app.hasCheckpoint && pane.prefs.databaseLayout==="single";onClicked:pane.adminCommand(false)}
            }
            Hint {text:"Режим сравнения охватывает весь диск. При сканировании действуют исключения. В базе могут появиться имена ранее недоступных файлов. MCP останется с обычными правами."}
        }
        RowLayout {
            visible:pane.advanced;spacing:10
            UiText{text:"Макс. потоков"}
            Field {
                id:workers;Layout.preferredWidth:76;text:String(pane.prefs.workers)
                Accessible.name:"Число потоков от 1 до 64"
                validator:IntValidator{bottom:1;top:64}
                onEditingFinished:{pane.prefs.workers=Math.max(1,Math.min(64,Number(text)||8));text=String(pane.prefs.workers);pane.app.autoMode(pane.app.autoEnabled)}
            }
            UiText{text:"Пакет SQLite";Layout.leftMargin:14}
            Field {
                Layout.preferredWidth:108;text:String(pane.prefs.batch)
                Accessible.name:"Размер пакета от 128 до 65536"
                validator:IntValidator{bottom:128;top:65536}
                onEditingFinished:{pane.prefs.batch=Math.max(128,Math.min(65536,Number(text)||8192));text=String(pane.prefs.batch);pane.app.autoMode(pane.app.autoEnabled)}
            }
        }
        RowLayout {
            visible:pane.advanced;spacing:10
            UiText {text:"Сборка индекса"}
            Choice {
                objectName:"database-layout"
                label:"Способ сборки базы"
                Layout.preferredWidth:236
                model:["Единая база","По томам · эксперимент"]
                currentIndex:pane.prefs.databaseLayout==="per-volume"?1:0
                enabled:!pane.active && !pane.app.hasCheckpoint
                onActivated:function(i){pane.prefs.databaseLayout=i===1?"per-volume":"single"}
            }
        }
        Hint {visible:pane.advanced && pane.prefs.databaseLayout==="per-volume";text:"Каждый том получит отдельный снимок для восстановления. Для поиска и отслеживания они объединятся в одну базу. Потребуется дополнительное место."}
        Hint {visible:pane.advanced;text:"Очередь папок сохраняется автоматически. Пауза и отмена действуют после завершения текущего пакета."}
    }
}
