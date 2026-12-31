import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import SystemIndexer

Item {
    id: owner

    required property var app
    readonly property bool compact: width < 880
    readonly property bool shortView: height < 600
    readonly property bool dialogOpen: editor.visible || confirm.visible
    readonly property bool starred: favorites.some(function(s){return s.toLowerCase()===owner.path.toLowerCase()})
    readonly property var favorites: {
        try {
            var list=JSON.parse(app.preferences.registryFavorites)
            return Array.isArray(list)?list:[]
        } catch(e) {return []}
    }
    readonly property var labels: ["Редактор","Избранное","Журнал","Автозагрузка","Программы"]
    readonly property var examples: [
        {name:"Параметры пользователя",path:"HKEY_CURRENT_USER\\Software"},
        {name:"Рабочий стол",path:"HKEY_CURRENT_USER\\Control Panel\\Desktop"},
        {name:"Настройки проводника",path:"HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"},
        {name:"Сведения о Windows",path:"HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"}
    ]
    property string path: "HKEY_CURRENT_USER"
    property int tab: 0
    property bool loading: false
    property bool writing: false
    property string error: ""
    property var branchData: ({rows:[],levels:[]})
    property var record: null
    property var list: ({rows:[]})
    property var selected: null
    property var job: ({})
    property var proposal: ({})
    property var review: ({})
    property var found: null
    property var previous: []
    property var next: []
    property int offset: 0
    property var restoreName: null
    property bool loadingValue: false
    property string term: ""
    property string listFilter: ""
    property int listSort: 0
    readonly property bool isSearch: !!found
    readonly property bool allowEdit: branchData.can_write===true && !!selected && selected.editable===true && !isSearch && !loading
    readonly property var shown: isSearch ? found.rows : branchData.rows || []
    readonly property var listed: {
        var needle=listFilter.trim().toLowerCase()
        var src=tab===1?favorites.map(function(p){return {path:p,name:owner.lastName(p),favorite:true}}).concat(examples.filter(function(e){return !favorites.includes(e.path)})):list.rows||[]
        var matches=src.filter(function(r){
            return !needle || [r.name,r.details,r.path,r.version,r.state,r.scope,r.source,r.action].join(" ").toLowerCase().includes(needle)
        })
        if(tab===4 && listSort===1)matches.sort(function(a,b){return (b.bytes||0)-(a.bytes||0)})
        if(tab===4 && listSort===2)matches.sort(function(a,b){return String(b.date||"").localeCompare(String(a.date||""))})
        return matches
    }
    Backend { id: reader }

    function lastName(p){return p.slice(p.lastIndexOf("\\")+1)}
    function shortRoot(p){return p.replace(/^HKEY_CURRENT_USER/,"HKCU").replace(/^HKEY_LOCAL_MACHINE/,"HKLM").replace(/^HKEY_CLASSES_ROOT/,"HKCR").replace(/^HKEY_USERS/,"HKU").replace(/^HKEY_CURRENT_CONFIG/,"HKCC")}
    function toggleFavorite(p){
        var rest=favorites.filter(function(x){return x.toLowerCase()!==p.toLowerCase()})
        var remove=rest.length!==favorites.length
        if(!remove)rest.unshift(p)
        app.preferences.registryFavorites=JSON.stringify(rest)
        app.preferences.sync()
        app.tell(remove?"Раздел убран из избранного":"Раздел добавлен в избранное")
        if(tab===1)record=null
    }
    function caption(name) {return name===""?"(По умолчанию)":name||""}
    function actionText(value) {
        return ({create:"Создание",edit:"Изменение",delete:"Удаление",undo:"Откат"})[value] || "Запись"
    }
    function statusText(value) {
        return ({applied:"Применено",reverted:"Отменено",prepared:"Проверить",failed:"Сбой",unreadable:"Недоступно"})[value]||""
    }
    function previewText(row) {
        if(!row)return "Параметр отсутствует"
        return row.type+"   ·   "+(row.text===""?"пустое значение":row.text)
    }
    function cancelRead() {
        if(writing)return
        reader.cancelRead()
        loading=false
        loadingValue=false
    }
    function send(payload) {
        if(writing)return
        cancelRead()
        error=""
        job=payload;loading=true;writing=job.op==="apply";loadingValue=job.op==="value"
        reader.start("registry",JSON.stringify(payload),0,500)
    }
    function open(p,name,step) {
        if(writing || !p)return
        if(tab!==0){tab=0;listFilter="";record=null}
        restoreName=name===undefined ? null : name
        send({op:"browse",path:p,step:step||0})
    }
    function back(){
        if(isSearch){clearSearch();return}
        if(previous.length)open(previous[previous.length-1],null,-1)
    }
    function forward(){if(next.length)open(next[next.length-1],null,1)}
    function up(){if(path.includes("\\"))open(path.slice(0,path.lastIndexOf("\\")))}
    function change(index) {
        if(writing)return
        cancelRead()
        tab=index;offset=0;listFilter="";listSort=0;record=null;error=""
        list=({rows:[]})
        reload()
    }
    function reload(){
        if(tab===0)open(path,selected?selected.name:null)
        else if(tab!==1)send({op:["","","history","startup","programs"][tab],offset:offset})
    }
    function search() {
        if(!term.trim()){clearSearch();return}
        send({op:"search",path:path,term:term.trim()})
    }
    function clearSearch(){
        cancelRead();found=null;term="";error="";selected=null
        workspace.clearSearch()
    }
    function focusAddress(){
        if(tab!==0)change(0)
        Qt.callLater(function(){workspace.focusAddress()})
    }
    function focusSearch(){if(tab===0)workspace.focusSearch();else inventory.focusSearch()}
    function dismissView(){
        if(dialogOpen || writing)return
        if(loading)cancelRead()
        else if(tab!==0){if(listFilter)inventory.clearSearch();else if(record)record=null;else change(0)}
        else if(isSearch || term)clearSearch()
        else if(selected)selected=null
    }
    function select(row){
        selected=row
        if(!isSearch && row && row.size<=65536) {
            send({op:"value",path:path,name:row.name,stamp:row.stamp})
        }
    }
    function follow(row) {
        if(!row)return
        if(isSearch){open(row.path,row.branch?null:row.name);return}
        if(!row.editable || !branchData.can_write){select(row);return}
        send({op:"value",path:path,name:row.name,stamp:row.stamp,edit:true})
    }
    function createValue(){
        if(!loading && branchData.can_write && !isSearch)editor.begin(null)
    }
    function deleteValue(){
        if(allowEdit)preview({action:"delete",path:path,name:selected.name,stamp:selected.stamp})
    }
    function preview(options){
        review=({})
        proposal=options
        send(Object.assign({},options,{op:"preview"}))
    }
    function commit(){
        send(Object.assign({},proposal,{op:"apply",token:review.token,confirm:review.action}))
        review=({});proposal=({})
    }
    function handle(v) {
        loading=false;writing=false;loadingValue=false
        if(job.op==="apply" || job.op==="preview")job={op:job.op}
        if(v.error) {
            if(editor.visible)editor.issue=v.error
            else error=v.error
            if(job.op==="browse")workspace.restoreAddress()
            if(job.op==="value")selected=null
            return
        }
        if(job.op==="browse"){
            if(path.toLowerCase()!==v.path.toLowerCase() && branchData.path) {
                if(job.step===-1){next=next.concat([path]).slice(-60);previous=previous.slice(0,-1)}
                else {
                    previous=previous.concat([path]).slice(-60)
                    next=job.step===1?next.slice(0,-1):[]
                }
            }
            path=v.path;branchData=v;found=null;term=""
            var name=restoreName
            restoreName=null
            var matches=name===null?[]:v.rows.filter(function(x){return x.name===name})
            selected=matches.length?matches[0]:null
            workspace.loaded()
            if(selected && selected.size<=65536)select(selected)
        }else if(job.op==="value") {
            selected=v
            if(job.edit)editor.begin(v)
        }else if(job.op==="search"){
            found=v;selected=null;workspace.resultsReady()
        }else if(job.op==="preview"){
            review=v
            confirm.open()
        }else if(job.op==="apply"){
            if(editor.visible)editor.close()
            if(tab===2) {
                record=null;reload()
            } else open(v.path,v.name)
            app.tell(v.action==="undo"?"Предыдущее значение восстановлено":"Изменение сохранено в журнале")
        }else {
            record=null;list=v;inventory.loaded()
        }
    }
    onVisibleChanged:{
        if(visible)Qt.callLater(function(){if(owner.visible && !owner.loading)owner.reload()})
        else if(!writing){cancelRead();selected=null;branchData=({rows:[],levels:[]});found=null;record=null;list=({rows:[]});review=({});proposal=({});job=({});workspace.reset()}
    }
    Timer {
        repeat:true;interval:25;running:owner.loading
        onTriggered:{
            try{var reply=reader.poll();if(reply)owner.handle(JSON.parse(reply))}
            catch(e){owner.loading=false;owner.writing=false;owner.error=String(e)}
        }
    }
    RegistryEdit {id:editor; desk:owner}
    ActionDialog {
        id:confirm;app:owner.app;prefix:"registry"
        title:owner.review.action==="undo"?"Откатить изменение?":owner.review.action==="delete"?"Удалить параметр?":"Сохранить параметр?"
        dangerous:owner.review.action==="delete"
        description:(owner.review.path||"")+"\n"+owner.caption(owner.review.name)
        detail:"Сейчас\n"+owner.previewText(owner.review.before)+"\n\nПосле применения\n"+owner.previewText(owner.review.after)
        actionText:owner.review.action==="undo"?"Восстановить":dangerous?"Удалить":"Сохранить"
        onAccepted:owner.commit()
        onRejected:{owner.review=({});owner.proposal=({})}
    }

    ColumnLayout {
        anchors.fill:parent;anchors.leftMargin:owner.app.margin;anchors.rightMargin:owner.app.margin
        anchors.topMargin:owner.shortView?9:19;anchors.bottomMargin:owner.shortView?8:16
        spacing:owner.shortView?7:13
        RowLayout {
            Layout.fillWidth:true;spacing:11
            UiText {text:"Реестр и программы";font.pixelSize:owner.shortView?22:27;font.weight:Font.DemiBold;font.letterSpacing:-.55}
            Item {Layout.fillWidth:true}
            UiText {visible:owner.loading && !owner.compact;text:owner.writing?"Сохранение…":owner.job.op==="search"?"Поиск…":"Чтение…";color:owner.app.muted;font.pixelSize:13}
            FlatButton {
                objectName:"registry-refresh"
                glyph:owner.loading?"close":"refresh";text:owner.loading?"Остановить":"Обновить"
                enabled:!owner.writing;visible:owner.tab!==1
                onClicked:owner.loading?owner.cancelRead():owner.reload()
            }
        }
        SectionTabs { app:owner.app; Layout.fillWidth:true;current:owner.tab;labels:owner.labels;prefix:"registry-tab";enabled:!owner.writing;onActivated:function(index){owner.change(index)} }
        Rectangle {
            Layout.fillWidth:true;visible:!!owner.error;implicitHeight:Math.max(40,issue.implicitHeight+16)
            radius:7;color:owner.app.control
            RowLayout {
                anchors.fill:parent;anchors.leftMargin:12;anchors.rightMargin:5;spacing:10
                Glyph {name:"alert";ink:owner.app.warn}
                UiText {id:issue;Layout.fillWidth:true;Layout.minimumWidth:0;text:owner.error;wrapMode:Text.WrapAnywhere;maximumLineCount:3}
                FlatButton {glyph:"close";hint:"Закрыть";subtle:true;onClicked:owner.error=""}
            }
        }
        RegistryBrowser {id:workspace;desk:owner;Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;visible:owner.tab===0;enabled:!owner.writing}
        RegistryInventory {id:inventory;desk:owner;Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumHeight:0;visible:owner.tab!==0;enabled:!owner.writing}
        RowLayout {
            Layout.fillWidth:true;visible:!owner.shortView;spacing:8
            Glyph { name:owner.tab>=3?"eye":"shield";ink:owner.app.accent;implicitHeight:16;implicitWidth:16 }
            UiText {
                Layout.fillWidth:true; Layout.minimumWidth:0;color:owner.app.muted;font.pixelSize:12
                text:owner.tab===3?"Показаны записи Run, RunOnce и папки автозагрузки. Управление доступно в параметрах Windows.":
                     owner.tab===4?"Список из разделов Uninstall. Размер указан издателем, часть приложений Microsoft Store может отсутствовать.":
                     owner.tab===2?"Журнал защищён учётной записью Windows. Откат доступен, пока значение совпадает с сохранённым.":
                     "Изменения применяются после подтверждения. Копия исходного значения сохраняется в журнале."
            }
            UiText {color:owner.app.faint;font.pixelSize:12;text:owner.tab===0?(owner.found||owner.branchData).elapsed!==undefined?(owner.found||owner.branchData).elapsed+" мс":"":owner.list.elapsed!==undefined?owner.list.elapsed+" мс":""}
        }
    }
}
