import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import SystemIndexer

Item {
    id: pane
    required property var app
    readonly property bool small: width<910
    readonly property bool shortWindow: height<600
    readonly property bool dialogOpen: ask.visible
    property int tab: 0
    property bool loading: false
    property bool writing: false
    property bool reviewing: false
    property string error: ""
    property string feedback: ""
    property string task: ""
    property string category: ""
    property var selectedGroups: []
    property var markedGroups: []
    function markGroup(group){
        var next=markedGroups.slice()
        var i=next.indexOf(group)
        if(i<0)next.push(group)
        else next.splice(i,1)
        markedGroups=next
    }
    function showMarked(only){
        if(markedGroups.length<2)files(markedGroups[0]||"",only)
        else files("",only,markedGroups)
    }
    property bool eligibleOnly: false
    property var result: ({rows:[]})
    property var metrics: ({})
    property var overview: ({groups:[]})
    property var selection: ({})
    property var review: ({rows:[]})
    property var pending: ({})
    property var rules: ([])
    property var excluded: ([])
    property var archive: ([])
    property var record: null
    property int offset: 0
    property int pageSize: 100
    property int days: 30
    property int minMB: 0
    property int volumeIndex: 0
    property double memoryUsed: 0
    property string lastCheck: ""
    property int refreshVersion: -1
    property int inspectedVersion: -1
    readonly property int chosen: Object.keys(selection).length
    readonly property var driveList: ["Все диски"].concat((app.summary.rows||[]).map(function(x){return x.path}))
    readonly property var titles: ["Обзор","Файлы","Карантин","Исключения","Обслуживание"]
    readonly property var icons: ({temp:"timer",browser_cache:"globe",crash_dumps:"alert",logs:"file",build_cache:"code",downloads_old:"export",large_old:"sizes",installers:"apps",recycle_bin:"trash",empty_dirs:"empty",duplicates:"copy"})
    readonly property var paletteColors: app.dark ?
        ["#56dbb6","#77b3ff","#ed9a88","#f4bf65","#b49df2","#6bd3e1","#8799ce","#d592c8","#c0c881","#98afc5","#88c7a4"] :
        ["#008462","#2b6ec3","#be4d36","#a76703","#7954bc","#168796","#5064ad","#a04285","#687915","#637d98","#2d8155"]
    readonly property var displayRows: reviewing ? (review.rows||[]) : tab===2 && record ? record.rows || [] : result.rows||[]
    readonly property real selectedBytes: displayRows.reduce(function(n,r){return n+(selection[r.id]?Number(r.bytes):0)},0)
    Backend { id: reader }
    function trim(){
        if(loading||writing)return
        overview=({groups:[]});result=({rows:[]});review=({rows:[]});record=null;archive=[];excluded=[];selection=({});lastCheck="";refreshVersion=-1;reviewing=false
    }
    function notify(text) { feedback=text; noteTimer.restart() }
    function request(name,options,page,limit) {
        if(writing)return
        if(loading)reader.cancelRead()
        loading=true; task=name; error=""; feedback=""
        writing=!!options && options.dry_run===false || name==="maintenance_run" || name==="maintenance_backup"
        reader.start(name,JSON.stringify(options||{}),page||0,limit||pageSize)
    }
    function options() {
        var args={older_than_days:days,min_bytes:minMB*1048576}
        if(volumeIndex>0 && driveList[volumeIndex])args.under=driveList[volumeIndex]
        if(tab===1 && selectedGroups.length>1)args.categories=selectedGroups
        else if(tab===1 && category)args.category=category
        if(tab===1 && eligibleOnly)args.quarantine_only=true
        return args
    }
    function change(to) {
        if(writing)return
        if(to===1&&tab!==1){category="";eligibleOnly=false;selectedGroups=[]}
        tab=to; offset=0; reviewing=false; record=null; selection=({}); error="";feedback=""
        if(to===0 && lastCheck && refreshVersion===app.revision && !loading)return
        reload()
    }
    function files(group,only,multiple) {
        if(writing)return
        selectedGroups=multiple||[];category=group||""; eligibleOnly=!!only; tab=1; offset=0
        selection=({}); reviewing=false; record=null; reload()
    }
    function reload() {
        if(writing || !visible)return
        selection=({}); reviewing=false; review=({rows:[]}); pending=({})
        if(tab===0 || tab===1){
            inspectedVersion=app.revision
            request("cleaner_scan",options(),offset,tab===0 ? 1 : pageSize)
        }else if(tab===2) {
            request("cleaner_history",record?{operation_id:record.operation_id}:{},record?0:offset,record?200:pageSize)
        }else if(tab===3) request("cleaner_rules",{},offset)
        else {memoryUsed=reader.memory(false);request("maintenance_status",{})}
    }
    function filterChanged() { offset=0;refreshVersion=-1;reload() }
    function toggle(row){
        if(reviewing||loading||row.state && row.state!=="quarantined")return
        var next=Object.assign({},selection)
        if(next[row.id])delete next[row.id]
        else next[row.id]=true
        selection=next
    }
    function selectPage(){
        if(loading||reviewing)return
        var next={}
        if(!chosen)displayRows.forEach(function(r){if(!r.state || r.state==="quarantined")next[r.id]=true})
        selection=next
    }
    function inspect(verb,extra) {
        if(loading)return
        var opts=extra||{ids:Object.keys(selection).map(Number)}
        if(record)opts.operation_id=record.operation_id
        pending={name:verb,args:opts}
        request(verb==="cleaner_apply"?"cleaner_preview":verb,opts)
    }
    function confirmPreview() {
        if(!pending.name || writing)return
        var name=pending.name
        var v=review
        var names=(v.rows||[]).filter(function(r){return r.eligible}).map(function(r){return r.path})
        var amount="Файлов: "+app.number(v.eligible_count)+" · "+app.bytes(v.eligible_bytes)
        ask.dangerous=name==="cleaner_purge"
        ask.acknowledge=ask.dangerous
        ask.title=name==="cleaner_apply"?"Переместить в карантин?":name==="cleaner_restore"?"Восстановить выбранное?":name==="cleaner_purge"?"Удалить безвозвратно?":v.action==="include"?"Убрать из исключений?":"Защитить от очистки?"
        ask.description=name==="cleaner_apply" ? amount+". Файлы можно будет восстановить. Место освободится после отдельной очистки карантина." :
            name==="cleaner_restore" ? amount+". Программа вернёт файлы в исходные папки. Существующие файлы останутся на месте." :
            name==="cleaner_purge" ? amount+". Эти файлы исчезнут из карантина навсегда. Восстановить их не получится." :
            v.action==="include"?"Эти пути снова попадут в анализ Cleaner.":"Cleaner пропустит эти пути при следующих проверках. Они останутся в поиске."
        ask.actionText=name==="cleaner_apply"?"В карантин":name==="cleaner_restore"?"Восстановить":name==="cleaner_purge"?"Удалить навсегда":v.action==="include"?"Убрать":"Исключить"
        ask.detail=(v.paths||names).join("\n")
        ask.open()
    }
    function commit() {
        var verb=pending.name==="cleaner_apply"?"quarantine":review.action
        var opts=Object.assign({},pending.args,{dry_run:false,preview_token:review.preview_token,confirm:verb})
        request(pending.name,opts)
    }
    function back() {
        if(writing)return
        if(reviewing){reviewing=false;review=({rows:[]});pending=({});error="";return}
        if(tab===2&&record){record=null;reload();return}
        if(tab!==0)change(0)
    }
    function stop() {
        if(!loading||writing)return
        reader.cancelRead();loading=false;error="Проверка остановлена. Повторите её, когда будете готовы."
    }
    function dismissView(){if(loading)stop();else if(chosen&&!reviewing)selection=({});else back()}
    function handle(v) {
        loading=false
        var changed=writing
        writing=false
        if(v.error){
            error=v.error
            if(!changed&&!reviewing && task==="cleaner_scan" && tab===1)result=({rows:[]})
            if(!changed&&!reviewing && task==="cleaner_history"){record=null;archive=[]}
            return
        }
        if(changed){
            reviewing=false;selection=({});pending=({});review=({rows:[]});refreshVersion=-1
            var notice=v.summary || "Изменения сохранены"
            if(task==="maintenance_run")notice=v.complete?"Обслуживание завершено":"Часть журнала занята. Повторите позже."
            if(task==="maintenance_backup")notice="Копия готова · "+v.path
            if(task==="cleaner_exclude")notice=v.action==="include"?"Исключение снято":"Выбранное добавлено в исключения"
            if(task==="cleaner_apply"){tab=2;record={operation_id:v.operation_id};offset=0}
            if(v.refresh_recommended && !app.indexBusy)app.runIndex("refresh")
            if(visible){reload();notify(notice)}else app.tell(notice)
            return
        }
        if(task==="cleaner_scan"){
            if(tab===0){
                overview=v;lastCheck=Qt.formatTime(new Date(),"HH:mm");refreshVersion=inspectedVersion
            }else result=v
        }else if(task==="cleaner_rules"){
            rules=v.rules||[];excluded=v.exclusions||[]
            result=v
        }else if(task==="cleaner_history"){
            if(v.operation_id)record=v
            else {archive=v.rows||[];result=v}
        }else if(task==="maintenance_status"){
            metrics=v
            if(v.check==="integrity_check")notify(v.integrity==="ok"?"Проверка пройдена. Структура базы в порядке.":"В базе найдены ошибки")
        }else if(task==="cleaner_exclude"){
            review=v;confirmPreview()
        }else{
            review=v;reviewing=true
        }
    }
    onVisibleChanged: {
        if(visible) Qt.callLater(function(){if(pane.visible&&!pane.loading)pane.reload()})
        else if(!writing){reader.cancelRead();loading=false;reviewing=false;selection=({});record=null;error=""}
    }
    Timer { id:noteTimer; interval:7400; onTriggered:pane.feedback="" }
    Timer {
        interval:30; repeat:true;running:pane.loading
        onTriggered:{
            try{var reply=reader.poll();if(reply)pane.handle(JSON.parse(reply))}
            catch(e){pane.loading=false;pane.writing=false;pane.error=String(e)}
        }
    }
    ActionDialog { id:ask;app:pane.app;prefix:"cleaner";onAccepted:pane.commit() }
    ColumnLayout {
        anchors.fill:parent
        anchors.leftMargin:pane.app.margin;anchors.rightMargin:pane.app.margin
        anchors.topMargin:pane.shortWindow?10:20;anchors.bottomMargin:pane.shortWindow?7:16
        spacing:pane.shortWindow?7:13
        RowLayout {
            Layout.fillWidth:true;spacing:12
            UiText { text:"Cleaner"; font.pixelSize:pane.shortWindow?23:28; font.weight:Font.DemiBold; font.letterSpacing:-.55 }
            UiText { visible:!pane.small; text:"Очистка и обслуживание"; color:pane.app.muted; font.pixelSize:14; Layout.alignment:Qt.AlignBottom; Layout.bottomMargin:4 }
            Item { Layout.fillWidth:true }
            UiText { color:pane.app.muted; font.pixelSize:12; visible:!pane.loading&&!pane.small&&pane.tab===0&&!!pane.lastCheck; text:"Проверка в "+pane.lastCheck }
            FlatButton {
                objectName:"cleaner-refresh"
                text:pane.loading ? (pane.writing?"Выполнение…":"Остановить") : pane.tab===0?"Проверить снова":"Обновить"
                primary:pane.tab===0&&!pane.loading; glyph:pane.loading?"close":pane.tab===0?"scan":"refresh"
                enabled:!pane.writing
                onClicked:pane.loading?pane.stop():pane.reload()
            }
        }
        SectionTabs {
            Layout.fillWidth:true; app:pane.app; labels:pane.titles; current:pane.tab; prefix:"cleaner-tab"
            enabled:!pane.writing;onActivated:function(index){pane.change(index)}
        }
        Rectangle {
            visible:!!pane.error||!!pane.feedback
            Layout.fillWidth:true; implicitHeight:Math.max(38,feedbackText.implicitHeight+16)
            radius:6; color:pane.app.control
            RowLayout {
                anchors.fill:parent; anchors.leftMargin:12;anchors.rightMargin:6;spacing:8
                Glyph { name:pane.error?"alert":"check";ink:pane.error?pane.app.warn:pane.app.accent; width:17;height:17 }
                UiText { id:feedbackText;text:pane.error||pane.feedback;Layout.fillWidth:true; Layout.minimumWidth:0; wrapMode:Text.WrapAnywhere;maximumLineCount:3;font.pixelSize:13 }
                FlatButton { visible:!!pane.error;text:"Повторить";subtle:true;onClicked:pane.reload() }
                FlatButton { glyph:"close";hint:"Закрыть сообщение";subtle:true;onClicked:{pane.error="";pane.feedback=""} }
            }
        }
        Item {
            Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;clip:true
            CleanerOverview { desk:pane;visible:pane.tab===0;anchors.fill:parent }
            CleanerList { desk:pane;visible:pane.tab===1||pane.tab===2&&!!pane.record;anchors.fill:parent }
            CleanerRecords { desk:pane;visible:pane.tab===2&&!pane.record||pane.tab===3;anchors.fill:parent }
            CleanerMaintenance { desk:pane;visible:pane.tab===4;anchors.fill:parent }
            Rectangle {
                visible:pane.loading;anchors.fill:parent;z:3;color:Qt.alpha(pane.app.canvas,.9)
                MouseArea { anchors.fill:parent }
                Column {
                    anchors.centerIn:parent;spacing:14
                    BusyIndicator {anchors.horizontalCenter:parent.horizontalCenter; running:pane.visible&&pane.loading; width:38;height:38}
                    UiText { text:pane.writing?"Сохраняем изменения…":pane.task==="cleaner_scan"?"Проверяем индекс…":"Проверяем данные…";font.pixelSize:15 }
                }
            }
        }
    }
}
