
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Dialogs
import QtCore
import SystemIndexer

ApplicationWindow {
    id: win
    objectName: "system-indexer-main"
    property bool trayReady: false
    property bool exiting: false
    property int startupState: 0
    readonly property string versionText: backend.version()
    title: "SystemIndexer  ·  " + versionText
    width: 1240
    height: 804
    minimumWidth: 760
    minimumHeight: 500
    visible: true
    color: canvas
    font.family: "Segoe UI"
    font.pixelSize: 14

    // Theme values are shared by the navigation, forms, table and dialogs.
    readonly property bool dark: prefs.dark
    readonly property bool narrow: width < 1010
    readonly property bool tight: width < 860
    readonly property int margin: narrow ? 19 : 28
    readonly property var diskColors:dark?["#77b1f5","#b1a1ed","#f3bc6f","#ed968b","#59d1ad","#85cfda"]:["#316db2","#7463b6","#a76b20","#c05b59","#00825d","#398391"]
    readonly property color canvas: dark ? "#14191e" : "#fcfdfd"
    readonly property color side: dark ? "#101419" : "#f1f4f6"
    readonly property color field: dark ? "#1b222a" : "#ffffff"
    readonly property color control: dark ? "#202831" : "#f6f8f9"
    readonly property color raised: dark ? "#222b34" : "#ffffff"
    readonly property color ink: dark ? "#eef3f5" : "#182529"
    readonly property color muted: dark ? "#a1afbd" : "#52636f"
    readonly property color faint: dark ? "#91a1b1" : "#60707c"
    readonly property color divider: dark ? "#2a333c" : "#dee5e9"
    readonly property color dividerStrong: dark ? "#394652" : "#c7d2d9"
    readonly property color hover: dark ? "#232e36" : "#e8eff3"
    readonly property color selectionFill: dark ? "#183a35" : "#d8f1e8"
    readonly property color accent: dark ? "#60deba" : "#007254"
    readonly property color accentHover: dark ? "#85edcd" : "#005d47"
    readonly property color accentPressed: dark ? "#40c59f" : "#004b38"
    readonly property color selectText: "#176850"
    readonly property color primaryInk: dark ? "#0e2a22" : "#ffffff"
    readonly property color focusRing: dark ? "#a5dfef" : "#1558a2"
    readonly property color warn: dark ? "#f2bd70" : "#955309"
    readonly property color bad: dark ? "#ff9d96" : "#b12929"
    readonly property color blue: dark ? "#85b8f2" : "#2668a9"
    readonly property color lavender: dark ? "#b6a4ed" : "#6e4eaa"
    palette.window: canvas
    palette.windowText: ink
    palette.text: ink
    palette.buttonText: ink
    palette.base: field
    palette.button: control
    palette.highlight: selectText
    palette.highlightedText: "white"
    palette.placeholderText: muted
    palette.toolTipBase: raised
    palette.toolTipText: ink

    Backend { id: backend }
    Backend { id: summaryReader }
    Backend { id: mapReader }
    Backend { id: fileOps }
    Settings {
        id: prefs
        location: backend.settings()
        property bool dark: true
        property bool compact: false
        property int pageSize: 200
        property string databaseLayout: "single"
        property string driveProfile: "auto"
        property string scanEngine: "auto"
        property int workers: 8
        property int batch: 8192
        property bool autoUpdate: true
        property bool backgroundMode: false
        property int interval: 3
        property string sortKey: "name"
        property bool ascending: true
        property bool foldersFirst: true
        property real nameWidth: 280
        property bool showMap: false
        property real mapHeight: 0
        property string exclusions: ""
        property bool firstSetup: true
        property string savedRoots: ""
        property string registryFavorites: "[]"
    }
    property alias preferences: prefs
    property alias searchBox: query
    property alias resultsView: results
    property alias cleanerView: cleaner
    property alias registryView: registry
    property string mode: "overview"
    property var setupInfo: ({})
    property var summary: ({ rows: [] })
    property var state: ({stats:{},info:{}})
    property string database: ""
    property string roots: ""
    property string exclusions: ""
    property bool hasDb: false
    property bool hasCheckpoint: false
    property bool ready: false
    property bool busy: false
    property bool summaryBusy: false
    property bool mapBusy: false
    property bool fileBusy: false
    property string mapKey: ""
    property bool mapVisible: mode==="tree" && prefs.showMap && !query.text.trim()
    property bool readingMore: false
    property bool hasMore: false
    property bool prepend: false
    property int baseOffset: 0
    property int offset: 0
    property int latency: -1
    property int firstRunSeconds: 0
    property int revision: -1
    property string generation: ""
    property int lastSerial: 0
    property int lastCheck: 0
    property string taskName: ""
    property string job: ""
    property string notice: ""
    property string problem: ""
    property string indexError: ""
    property string message: ""
    property string pathText: ""
    property string requestedAddress: ""
    property var parentId: null
    property var folderAnchor: null
    property var ancestors: []
    property var rows: []
    property var mapRows: []
    property var history: []
    property var future: []
    property var scrollMemory: ({})
    property real restoreY: 0
    property var selected: ({})
    property int selectionCount: Object.keys(selected).length
    property var menuData: ({})
    property var fileClipboard: ({paths:[],cut:false})
    property bool liveReload: false
    property bool liveRead: false
    property bool pendingFileRefresh: false
    property var fileTrashPaths: []
    property string fileDialogKind: ""
    property string fileDialogPath: ""
    property string fileDialogName: ""
    property bool showFilters: false
    property int kind: -1
    property string ext: ""
    property string minMB: ""
    property string maxMB: ""
    property string within: ""
    property string matchType: ""
    property bool filtered: kind>=0 || !!ext || !!minMB || !!maxMB || !!within || !!matchType
    property bool stale: false
    property bool autoEnabled: prefs.autoUpdate
    property bool indexBusy: !!state.busy && (!state.auto || !!state.paused || !!state.stats && (state.stats.elapsed_ms>=150 || state.stats.phase==="prepare"))
    property bool paused: !!state.paused
    property bool autoWatching: hasDb && autoEnabled && !indexError && !paused
    property string activity: indexError ? "Требует внимания" : paused ? "На паузе" :
        indexBusy ? phaseText(state.stats.phase) : pendingFileRefresh || state.pending_files ? "Сверка файлов в очереди" : !hasDb ? "Нет индекса" : state.external ? "В другом процессе" :
        autoEnabled ? "Отслеживание включено" : "Автообновление выкл."
    readonly property bool listing: ["tree","search","changes","errors","sizes","empty","duplicate_candidates","verified_duplicates","tools"].indexOf(mode)!==-1
    readonly property int rowHeight: prefs.compact ? 32 : 41
    readonly property int pageSize: Math.min(1000,Math.max(25,prefs.pageSize))
    readonly property var titles: ({"overview":"Обзор","search":"Результаты поиска","tree":"Проводник","changes":"Изменения","sizes":"Крупные файлы",
        "empty":"Пустые папки","duplicate_candidates":"Дубликаты","verified_duplicates":"Дубликаты","tools":"Инструменты","registry":"Реестр и программы","errors":"Ошибки сканирования",
        "scan":"Индексация","diagnostics":"Диагностика","settings":"Настройки","mcp":"Подключение ИИ","cleaner":"Cleaner"})
    readonly property string currentTitle: titles[mode] || ""
    readonly property var totals: {
        var value={files:0,dirs:0,bytes:0,errors:0}
        var data=summary.rows || []
        for (var i=0;i<data.length;i++) {
            value.files+=data[i].files
            value.dirs+=data[i].dirs
            value.bytes+=data[i].bytes
            value.errors+=data[i].errors
        }
        return value
    }

    // Restore high-speed wheel scrolling with inertial continuation. Qt's
    // default wheel step is too small for long directory listings.
    function wheelScroll(view, delta) {
        if (!view || !delta) return
        var velocity=view.verticalVelocity
        var target=-delta*16
        if (velocity*target<0) { view.cancelFlick(); velocity=0 }
        view.flick(0, -Math.max(-6500, Math.min(6500, target+velocity*0.65)))
    }
    function bytes(n, precision) {
        if (n===undefined || n===null || isNaN(Number(n))) return "—"
        var units=["Б","КБ","МБ","ГБ","ТБ","ПБ","ЭБ"], i=0
        n=Number(n)
        while (n>=1024 && i<units.length-1) { n/=1024; ++i }
        var digits=i>0 ? (precision===undefined ? (n>=100 ? 1 : 2) : precision) : 0
        return n.toFixed(digits).replace(".",",")+" "+units[i]
    }
    function number(value) { return String(value||0).replace(/\B(?=(\d{3})+(?!\d))/g,"\u00a0") }
    function when(ts,format) { return ts ? Qt.formatDateTime(new Date(Number(ts)*1000),format || "dd.MM.yyyy  HH:mm") : "—" }
    function localPath(url) {
        var p=decodeURIComponent(url.toString().replace(/^file:\/\//,""))
        if(/^\/[A-Za-z]:/.test(p)) p=p.substring(1)
        else if(!p.startsWith("/")) p="//"+p
        return p.replace(/\//g,"\\")
    }
    function phaseText(name) {
        switch(name) {
        case "volumes": return "Создание снимков томов"
        case "merge": return "Объединение томов"
        case "mft": return "Чтение MFT"
        case "prepare": return "Подготовка поиска"
        case "publish": return "Сохранение индекса"
        case "scan": return "Сканирование"
        default: return "Проверка изменений"
        }
    }
    function actionText(name) {
        return ({created:"Создано",modified:"Изменено",removed:"Удалено",renamed:"Изменено имя"})[name] || name
    }
    function actionColor(name) {
        return name==="created" ? accent : name==="removed" ? bad : name==="renamed" ? lavender : blue
    }
    function typeIcon(r) {
        if (r.kind===1) return r.parent===null && !r.action ? "drive" : "folder"
        if (r.kind===2) return "link"
        var n=String(r.name||"").toLowerCase()
        if (/\.(zip|7z|gz|tar|rar|zst)$/.test(n)) return "archive"
        if (/\.(png|jpg|jpeg|webp|svg|dds|ico|gif|bmp|tif|heic)$/.test(n)) return "image"
        if (/\.(mkv|mp4|mov|avi|webm|flv)$/.test(n)) return "video"
        if (/\.(cpp|c|h|sql|qml|rs|py|js|json|ps1|sh|html|css|ts|toml|xml|ini|cs)$/.test(n)) return "code"
        if (/\.(exe|msi|bat|com|appx)$/.test(n)) return "apps"
        if (/\.(sqlite|db|sqlite3)$/.test(n)) return "database"
        return "file"
    }
    function typeInk(r) {
        var icon=typeIcon(r)
        return icon==="folder" || icon==="archive" ? warn : icon==="drive" || icon==="database" || icon==="code" ? accent :
               icon==="image" || icon==="video" ? lavender : icon==="apps" ? blue : muted
    }
    function tell(s) { notice=s; noticeTimer.restart() }
    function copyText(text) {
        if (!text) return
        clipboard.text=text
        clipboard.selectAll()
        clipboard.copy()
        tell("Скопировано")
    }
    function nativeOpen(row) {
        var e=backend.openNative(row.path||"",row.kind===1)
        if(e)tell(e)
    }
    function settingsData() {
        return JSON.stringify({layout:prefs.databaseLayout,profile:prefs.driveProfile,engine:prefs.scanEngine,workers:prefs.workers,batch:prefs.batch,interval:prefs.interval,auto:prefs.autoUpdate,roots:roots,exclude:exclusions})
    }
    function setup() {
        try {
            var info=JSON.parse(backend.setup(settingsData()))
            if(info.error) {indexError=info.error;return}
            setupInfo=info
            database=info.database
            hasDb=info.exists
            hasCheckpoint=info.checkpoint
            roots=(!hasDb && !hasCheckpoint && prefs.savedRoots) ? prefs.savedRoots : info.roots.join("\n")
            exclusions=(!hasDb && !hasCheckpoint) ? prefs.exclusions : info.exclude
            ready=true
            startupState=backend.background(0,autoEnabled)
            if(prefs.backgroundMode) Qt.callLater(function() {
                setTray(true)
                if(trayReady && info.background && hasDb) win.hide()
            })
            if(hasDb) {
                loadSummary()
                request(false)
            } else {
                mode="scan"
                if(autoEnabled && !hasCheckpoint && roots.length && prefs.firstSetup) firstRunSeconds=10
            }
            updateState()
        } catch(e){indexError=String(e);backend.log(indexError)}
    }
    function autoMode(yes) {
        prefs.autoUpdate=yes
        firstRunSeconds=0
        var e=backend.control("auto",settingsData())
        if(e) indexError=e
        else {indexError=""; updateState()}
        if(trayReady)setTray(true)
    }
    function setTray(yes) {
        trayReady=backend.background(yes?3:4,autoEnabled)===1
        prefs.backgroundMode=trayReady
        prefs.sync()
        if(yes && !trayReady)trayAction("unavailable")
    }
    function setStartup(yes) {
        var result=backend.background(yes?1:2,autoEnabled)
        startupState=backend.background(0,autoEnabled)
        if(result<0)tell(result===-2?"Автозапуск занят другой установкой":result===-3?
                         "Путь слишком длинный для автозапуска":"Не удалось изменить автозапуск")
    }
    function trayAction(action) {
        if(action==="toggle"){autoMode(!autoEnabled);return}
        if(action==="exit" && !registry.writing && !cleaner.writing && !fileBusy) {
            exiting=true
            prefs.sync()
            backend.background(4,false)
            Qt.quit()
            return
        }
        if(action==="unavailable") {
            trayReady=false;prefs.backgroundMode=false
            tell("Значок в области уведомлений недоступен. Окно останется открытым.")
        }
        if(action==="exit")tell("Дождитесь завершения текущей операции")
        if(win.visibility===Window.Minimized)win.showNormal()
        else win.show()
        if(Qt.platform.pluginName!=="offscreen") {
            win.raise()
            win.requestActivate()
        }
    }
    function hideToTray() {
        if(!trayReady || exiting)return false
        prefs.sync()
        win.hide()
        return true
    }
    function stopCountdown() { firstRunSeconds=0;prefs.firstSetup=false }
    function checkFolder(folder) {
        if(!folder || !hasDb || fileBusy)return
        var args=JSON.parse(settingsData())
        args.roots=folder
        var error=backend.control("subtree",JSON.stringify(args))
        if(error){tell(error);return}
        indexError=""
        updateState()
        tell("Сверяем папку и её содержимое")
    }
    function runIndex(action) {
        stopCountdown()
        if(action==="scan" && !roots.trim()) {indexError="Выберите диск или добавьте папку.";return}
        var e=backend.control(action,settingsData())
        if(e){indexError=e;return}
        if(action==="scan" || action==="resume") {
            prefs.savedRoots=roots
            prefs.exclusions=exclusions
        }
        if(action==="cancel" && state.auto)autoMode(false)
        indexError=""
        updateState()
    }
    function updateState() {
        if(!ready)return
        var next=JSON.parse(backend.progress())
        state=next
        var info=next.info || {}
        hasCheckpoint=!!info.checkpoint
        if(next.error && next.error!==indexError) indexError=next.error
        var finished=lastSerial!==next.serial
        var manual=finished && !next.auto
        lastSerial=next.serial
        if(finished && !next.error && !next.cancelled) {
            if(!indexBusy)indexError=""
            if(manual) tell("Индекс обновлён")
        }
        if(finished && next.cancelled && !next.auto)tell("Операция отменена")
        if (pendingFileRefresh && !next.busy && !next.pending_files && !next.error) {
            pendingFileRefresh=false
            if (hasDb) liveReload=true
        }
        var newGeneration=String(info.generation||info.revision_time||0)
        var replaced=!!generation && newGeneration!==generation
        var changed=revision>=0 && info.revision!==revision
        var outside=changed && !replaced && !manual && !busy && !fileBusy && !requestedAddress &&
                    mode==="tree" && pathText && info.delta && info.delta.from===revision &&
                    !affectsFolder(info.delta.paths, pathText)
        revision=info.revision===undefined ? -1 : info.revision
        generation=newGeneration
        var newlyReady=!hasDb && !!info.exists
        hasDb=!!info.exists
        if(!hasDb)return
        if(replaced || newlyReady || manual && !next.cancelled && !next.error && (next.task==="scan" || next.task==="resume")){
            // IDs and volume numbers belong to the previous generation.
            folderAnchor=folderAnchor && pathText?{path:pathText}:null
            history=[];future=[];ancestors=[];scrollMemory=({});parentId=null;baseOffset=0;rows=[];fileClipboard={paths:[],cut:false}
            mapRows=[];mapKey="";mapReader.cancelRead();mapBusy=false
            backend.cancelRead();busy=false;readingMore=false;liveRead=false
            requestedAddress="";pathText="";clearSelection();restoreY=0
            if(mode==="scan")go("overview")
        }
        if(changed || replaced || manual || newlyReady){
            loadSummary()
            if(!outside && (mode==="overview" || mode==="changes" || mode==="tree" || mode==="search" || mode==="sizes" || mode==="errors")) {
                liveReload=true
            } else if(!outside && listing) stale=true
        }
        reloadWhenReady()
    }
    function affectsFolder(paths, folder) {
        function key(s) { return String(s).replace(/\\/g,"/").replace(/\/+$/,"").toLowerCase()+"/" }
        var base=key(folder)
        return !paths || !paths.length || paths.some(function(p) {
            var target=key(p)
            return target.startsWith(base) || base.startsWith(target)
        })
    }
    function observeFiles(v) {
        if(v.index_updated===undefined && !v.refresh_recommended)return
        var e=backend.control("observe","{}")
        if(e)indexError=e
        if(v.index_error)indexError=v.index_error
        if(v.index_pending)pendingFileRefresh=true
        if(v.index_updated) {
            loadSummary()
            mapKey=""
            if(listing || mode==="overview") {
                if(mode==="verified_duplicates")stale=true
                else {liveReload=true;reloadWhenReady()}
            }
        }
    }
    function reloadWhenReady() {
        if(!liveReload || busy || searchDelay.running || rowMenu.visible || fileDialog.visible || fileConfirm.visible ||
                results.moving || fileBusy || !hasDb)return
        liveReload=false
        if(listing || mode==="overview")request(false,false,"",true)
    }
    function loadSummary() {
        if(!hasDb)return
        summaryBusy=true
        summaryReader.start("summary","",0,1)
    }
    function filters() {
        function mb(v) {return Math.round(Number(v.trim().replace(",","."))*1048576)}
        var min=minMB.trim()?mb(minMB):0
        var max=maxMB.trim()?mb(maxMB):null
        if(!isFinite(min)||min<0||max!==null&&(!isFinite(max)||max<min))throw new Error("Проверьте диапазон размеров в МБ.")
        return {name:query.text.trim(),kind:kind,ext:ext.trim(),min:min,max:max,path:within.trim(),mode:matchType,
                parent:parentId,address:requestedAddress,anchor:mode==="tree"?folderAnchor:null,
                sort:prefs.sortKey,ascending:prefs.ascending,foldersFirst:prefs.foldersFirst}
    }
    function clearFilters() { kind=-1;ext="";minMB="";maxMB="";within="";matchType="" }
    function findNow() {
        searchDelay.stop()
        if(mode!=="tree") {
            var target=query.text.trim().length || filtered ? "search" : "overview"
            if(target!==mode) { mode=target; rows=[]; offset=0; baseOffset=0; }
        }
        rows=[];clearSelection();restoreY=0;message=""
        request(false)
    }
    function changedQuery() {
        backend.cancelRead()
        busy=false;readingMore=false
        searchDelay.restart()
    }
    function focusSearch() {
        if(!query.visible)go("overview")
        query.forceActiveFocus();query.selectAll()
    }
    function trimCaches() {
        if(mode!=="cleaner")return
        rows=[];mapRows=[];scrollMemory=({});mapKey=""
        cleaner.trim()
        var before=backend.memory(false)
        Qt.callLater(function(){
            var after=backend.memory(true)
            cleaner.memoryUsed=after
            tell("Кэш очищен  ·  "+bytes(before,1)+" → "+bytes(after,1))
        })
    }
    function refresh() {
        searchDelay.stop()
        if(mode==="cleaner"){cleaner.reload();return}
        if(mode==="registry"){registry.reload();return}
        if(mode==="overview")loadSummary()
        if(mode==="settings"||mode==="mcp"||mode==="scan"||mode==="diagnostics")return
        request(false)
    }
    function go(page) {
        if(registry.writing){tell("Дождитесь сохранения параметра реестра");return}
        if(page==="registry")stopCountdown()
        if(page==="search"){if(mode!=="search"){go("overview")}focusSearch();return}
        if(mode==="tree")rememberScroll()
        searchDelay.stop();backend.cancelRead();mapReader.cancelRead()
        busy=false;readingMore=false;hasMore=false;mapBusy=false
        liveReload=false;liveRead=false
        if(page!==mode){rows=[];baseOffset=0}
        mode=page;offset=0;restoreY=0
        query.text="";requestedAddress="";showFilters=false;clearFilters()
        message="";problem="";clearSelection();stale=false;mapRows=[]
        if(page==="tree")restoreScroll()
        if(page==="overview")loadSummary()
        win.contentItem.forceActiveFocus()
        request(false)
    }
    function request(more,backwards,explicitJob,live) {
        if(!hasDb || !ready)return
        if(!explicitJob && !listing && mode!=="overview")return
        if(!explicitJob && mode==="verified_duplicates")return
        if(more && (busy||searchDelay.running||(!backwards&&!hasMore)||backwards&&baseOffset===0))return
        liveRead=!!live
        if(liveRead){
            offset=baseOffset
        }else if(!more){
            liveReload=false
            backend.cancelRead();busy=false
            if(!explicitJob && restoreY<=0)offset=0
            if(!explicitJob && !stale)clearSelection()
        }
        problem="";stale=false
        var args={}
        if(mode==="search"||mode==="tree"){
            try{args=filters()}catch(e){problem=String(e);return}
        }
        readingMore=!!more;prepend=!!backwards
        if(more)offset=backwards ? Math.max(0,baseOffset-pageSize) : baseOffset+rows.length
        job=explicitJob || (mode==="overview" ? "sizes" : mode)
        busy=true
        var limit=liveRead ? Math.max(pageSize,rows.length) : pageSize
        backend.start(job,JSON.stringify(args),offset,mode==="overview"?7:limit)
        if(!more && !explicitJob)requestMap(args)
    }
    function requestMap(args) {
        if(!mapVisible || !hasDb) {
            mapReader.cancelRead()
            mapBusy=false;mapRows=[];mapKey=""
            return
        }
        var key=JSON.stringify({mode:mode,args:args||{},revision:revision,generation:generation})
        if(key===mapKey && (mapBusy || mapRows.length))return
        mapKey=key
        mapReader.cancelRead()
        mapBusy=true
        mapReader.start("treemap",JSON.stringify(args||filters()),0,200)
    }
    function accept(v) {
        busy=false
        latency=v.elapsed===undefined?-1:v.elapsed
        if(v.error){
            problem=v.error
            readingMore=false;requestedAddress=""
            return
        }
        if(job==="diagnostics"||job==="optimize"){
            message=v.summary || ""
            tell(message)
            if(job==="optimize")loadSummary()
            return
        }
        if(job!==mode && !(mode==="overview"&&job==="sizes"))return
        message=v.summary || ""
        var incoming=v.rows||[]
        var keep=results.contentY
        var nextY=liveRead?keep:restoreY
        if(job==="tree"){
            var previousPath=folderAnchor?folderAnchor.path:""
            folderAnchor=v.anchor||null
            if(v.recovered) {
                if(previousPath && v.address!==previousPath)tell("Расположение изменилось. Открыта доступная папка.")
                baseOffset=0;offset=0;nextY=0;readingMore=false;clearSelection()
            }
        }
        if(liveRead){
            liveRead=false
            hasMore=!!v.has_more
            if(!incoming.length && baseOffset>0){
                offset=Math.max(0,baseOffset-pageSize);baseOffset=offset
                request(false,false,"",true)
                return
            }
            var identical=JSON.stringify(rows)===JSON.stringify(incoming)
            if(!identical) {
                if(!v.recovered)nextY=results.preservePosition(incoming,keep)
                var selectedNow=Object.assign({},selected)
                var byPath={}
                incoming.forEach(function(r){byPath[r.path]=r.id})
                rows.forEach(function(r){
                    if(selectedNow[r.path] && byPath[r.path]!==r.id)delete selectedNow[r.path]
                })
                selected=selectedNow
                rows=incoming
            }
            if(identical && (job!=="tree" || (pathText===v.address && parentId===v.parent)))return
        }else if(readingMore){
            if(prepend){
                var all=incoming.concat(rows)
                hasMore=hasMore||all.length>1200
                baseOffset=offset
                rows=all.slice(0,1200)
                nextY=keep+incoming.length*rowHeight
            }else{
                var merged=rows.concat(incoming)
                var drop=Math.max(0,merged.length-1200)
                hasMore=!!v.has_more
                rows=merged.slice(drop);baseOffset+=drop
                nextY=Math.max(0,keep-drop*rowHeight)
            }
        }else{
            rows=incoming;baseOffset=offset
            hasMore=!!v.has_more
        }
        if(job==="tree"){
            ancestors=v.ancestors||[]
            pathText=v.address||""
            parentId=v.parent===undefined ? null : v.parent
            requestedAddress=""
        }
        readingMore=false;restoreY=0
        results.position(nextY)
    }

    function scrollKey(){return JSON.stringify([parentId,prefs.sortKey,prefs.ascending,prefs.foldersFirst,rowHeight,pageSize])}
    function rememberScroll(){
        if(mode!=="tree" || query.text || filtered)return
        var pos=Math.max(0,results.contentY)
        var keys=Object.keys(scrollMemory)
        if(keys.length>=128)delete scrollMemory[keys[0]]
        scrollMemory[scrollKey()]={offset:baseOffset+Math.floor(pos/(pageSize*rowHeight))*pageSize,y:pos%(pageSize*rowHeight)}
    }
    function restoreScroll(){
        var saved=scrollMemory[scrollKey()]
        offset=saved?saved.offset:0
        restoreY=saved?saved.y:0
    }
    function navigate(id,address,direction,anchor) {
        if(!hasDb)return
        if(mode==="tree"){
            rememberScroll()
            var page={id:parentId,anchor:folderAnchor}
            if(direction!==-1)history=history.concat([page]).slice(-100)
            if(direction!==1)future=direction===-1?future.concat([page]):[]
        }else{history=[];future=[]}
        mode="tree";searchDelay.stop();query.text="";clearFilters()
        showFilters=false;clearSelection();rows=[];mapRows=[];baseOffset=0
        parentId=id;requestedAddress=address || "";folderAnchor=anchor||null
        if(!requestedAddress)restoreScroll()
        else{restoreY=0;offset=0}
        request(false)
    }
    function back() {
        if(mode!=="tree" || !history.length)return
        var target=history[history.length-1];history=history.slice(0,-1);navigate(target.id,"",-1,target.anchor)
    }
    function forward(){
        if(mode!=="tree" || !future.length)return
        var target=future[future.length-1];future=future.slice(0,-1);navigate(target.id,"",1,target.anchor)
    }
    function up(){
        if(mode!=="tree" || parentId===null)return
        navigate(ancestors.length>1?ancestors[ancestors.length-2].id:null)
    }
    function locate(row,inside){
        if(!row.path)return
        if(row.kind===1 && inside && row.id){navigate(row.id);return}
        if(row.parent!==undefined){navigate(row.parent);return}
        var path=row.path
        if(row.kind!==1 || !inside){
            var i=Math.max(path.lastIndexOf("\\"),path.lastIndexOf("/"))
            path=i>2?path.substring(0,i):path.substring(0,i+1)
        }
        navigate(null,path)
    }
    function activate(row) {
        if(mode==="errors" || row.action==="removed"){copyText(row.path);return}
        if(mode==="tree"&&!query.text&&row.kind!==1){nativeOpen(row);return}
        locate(row,true)
    }
    function clearSelection(){selected=({})}
    function pick(row,multi) {
        var set=multi?Object.assign({},selected):({})
        if(multi && set[row.path])delete set[row.path]
        else if(row.path)set[row.path]=true
        selected=set
    }
    function pickRange(first,last,append) {
        var set=append?Object.assign({},selected):({})
        for(var i=Math.max(0,Math.min(first,last));i<=Math.min(rows.length-1,Math.max(first,last));i++){
            if(rows[i].path)set[rows[i].path]=true
        }
        selected=set
    }
    function showMenu(row) {
        menuData=row
        if(!selected[row.path])pick(row,false)
        rowMenu.popup()
    }
    function exportCurrent(){exportDialog.open()}
    function copySelection(){copyText(Object.keys(selected).join("\n"))}
    function operationTarget() {
        if (mode==="tree" && pathText) return pathText
        if (mode==="tree") return ""
        var paths=Object.keys(selected)
        var value=paths.length ? paths[0] : ""
        if (!value) return ""
        var slash=Math.max(value.lastIndexOf("\\"),value.lastIndexOf("/"))
        return slash>2 ? value.substring(0,slash) : value.substring(0,slash+1)
    }
    function selectedFilePaths() {
        var paths=Object.keys(selected)
        return paths
    }
    function copyFiles(cut) {
        var paths=selectedFilePaths()
        if (!paths.length) { tell("Выберите файлы или папки"); return }
        fileClipboard={paths:paths,cut:!!cut}
        tell(cut ? "Объекты вырезаны · выберите папку и нажмите «Вставить»" : "Объекты скопированы · выберите папку и нажмите «Вставить»")
    }
    function startFileOperation(payload) {
        if (fileBusy) return
        fileBusy=true
        fileOps.start("file_operation",JSON.stringify(payload),0,1)
    }
    function finishFileOperation(v) {
        fileBusy=false
        if(v.index_updated!==undefined)clearSelection()
        observeFiles(v)
        if(v.error){tell(v.error);return}
        if(v.cut)fileClipboard={paths:[],cut:false}
        var text=v.op==="paste"?(v.cut?"Перемещено объектов · ":"Скопировано объектов · ")+number(v.count):
            v.op==="mkdir"?"Папка создана":v.op==="rename"?"Имя изменено":"Перемещено в корзину · "+number(v.count)
        if(v.index_pending)text+="  ·  Ожидает обновления базы"
        tell(text)
    }
    function pasteFiles(target) {
        if (!fileClipboard.paths.length) { tell("Буфер файлов пуст"); return }
        var destination=target||operationTarget()
        if (!destination) { tell("Откройте папку назначения в проводнике"); return }
        startFileOperation({op:"paste",sources:fileClipboard.paths,destination:destination,cut:fileClipboard.cut})
    }
    function trashFiles() {
        var paths=selectedFilePaths()
        if (!paths.length) { tell("Выберите файлы или папки"); return }
        fileTrashPaths=paths; fileConfirm.open()
    }
    function renameFile() {
        var paths=selectedFilePaths()
        if (paths.length!==1) { tell("Для переименования выберите один объект"); return }
        fileDialogKind="rename"; fileDialogPath=paths[0]
        fileDialogName=String(paths[0].substring(Math.max(paths[0].lastIndexOf("\\"),paths[0].lastIndexOf("/"))+1))
        fileDialog.open()
    }
    function createFolder() {
        var destination=operationTarget()
        if (!destination) { tell("Откройте папку, в которой нужно создать каталог"); return }
        fileDialogKind="mkdir"; fileDialogPath=destination; fileDialogName="Новая папка"; fileDialog.open()
    }
    function commitFileDialog() {
        var name=fileDialogName.trim()
        if (!name) { tell("Введите имя"); return }
        if (fileDialogKind==="rename") startFileOperation({op:"rename",path:fileDialogPath,name:name})
        else startFileOperation({op:"mkdir",destination:fileDialogPath,name:name})
        fileDialog.close()
    }
    function selectAllVisible(){var s={};for(var i=0;i<rows.length;i++)if(rows[i].path)s[rows[i].path]=true;selected=s}
    function cancelQuery(){backend.cancelRead();busy=false;readingMore=false;tell("Запрос остановлен")}
    function onEscapeKey(){
        if(mode==="cleaner"){cleaner.dismissView();return}
        if(mode==="registry"){registry.dismissView();return}
        if(rowMenu.visible)rowMenu.close()
        else if(selectionCount)clearSelection()
        else if(query.text || filtered){query.text="";clearFilters();findNow()}
        else if(showFilters)showFilters=false
        else if(busy){backend.cancelRead();busy=false;readingMore=false;tell("Запрос остановлен")}
        else if(mode==="tree")back()
    }
    function openScan(){go("scan")}
    Component.onCompleted: setup()
    onClosing: function(close) {
        if(hideToTray()){close.accepted=false;return}
        if(registry.writing){close.accepted=false;tell("Дождитесь сохранения параметра реестра");return}
        if(cleaner.writing || fileBusy){ close.accepted=false; tell("Дождитесь завершения файловой операции");return }
        prefs.sync()
    }
    TextEdit { id: clipboard; visible: false; textFormat: TextEdit.PlainText }
    Timer { id: noticeTimer; interval: 3000; onTriggered: win.notice="" }
    Timer { id: searchDelay; interval: 170; onTriggered: win.findNow() }
    Timer {
        running: win.firstRunSeconds>0
        interval: 1000; repeat: true
        onTriggered: {if(--win.firstRunSeconds===0)win.runIndex("scan")}
    }
    Timer { interval: win.indexBusy || win.pendingFileRefresh || win.liveReload || win.autoWatching ? 180 : 520; running: win.ready;repeat: true;onTriggered:win.updateState() }
    Timer {
        interval: 20
        repeat: true
        running: win.busy || win.mapBusy || win.summaryBusy || win.fileBusy
        onTriggered: {
            try {
                var s=""
                if(win.summaryBusy && (s=summaryReader.poll())){
                    win.summaryBusy=false
                    var info=JSON.parse(s)
                    if(info.error)win.problem=info.error
                    else win.summary=info
                }
                if(win.busy && (s=backend.poll()))win.accept(JSON.parse(s))
                if(win.mapBusy && (s=mapReader.poll())){
                    win.mapBusy=false
                    var map=JSON.parse(s)
                    if(!map.error && win.mapVisible && JSON.stringify(win.mapRows)!==JSON.stringify(map.rows||[]))win.mapRows=map.rows||[]
                    else if(map.error)win.tell(map.error)
                }
                if(win.fileBusy && (s=fileOps.poll()))win.finishFileOperation(JSON.parse(s))
            }catch(e){
                win.busy=false;win.mapBusy=false;win.summaryBusy=false;win.fileBusy=false;win.readingMore=false
                win.problem=String(e);backend.log(win.problem)
            }
        }
    }
    Shortcut { sequence: "Ctrl+K"; enabled:!registry.dialogOpen; onActivated: win.focusSearch() }
    Shortcut { sequence: "Ctrl+F"; enabled:!registry.dialogOpen; onActivated: win.mode==="registry"?registry.focusSearch():win.focusSearch() }
    Shortcut { sequence: "Ctrl+L"; enabled:!registry.dialogOpen; onActivated: { if(win.mode==="registry"){registry.focusAddress();return} if(win.mode!=="tree")win.go("tree"); results.focusAddress() } }
    Shortcut { sequence: "Alt+Left"; enabled:!registry.dialogOpen;onActivated: win.mode==="registry" && registry.tab===0?registry.back():win.back() }
    Shortcut { sequence: "Alt+Right"; enabled:!registry.dialogOpen;onActivated: win.mode==="registry" && registry.tab===0?registry.forward():win.forward() }
    Shortcut { sequence: "Alt+Up"; enabled:!registry.dialogOpen;onActivated: win.mode==="registry" && registry.tab===0?registry.up():win.up() }
    Shortcut { sequence: "F5"; enabled:!registry.dialogOpen; onActivated: win.refresh() }
    Shortcut { sequence: "Escape"; enabled: !confirm.visible && !rowMenu.visible && !fileConfirm.visible && !fileDialog.visible && !cleaner.dialogOpen && !registry.dialogOpen;onActivated: win.onEscapeKey() }
    FileDialog {
        id: exportDialog
        fileMode: FileDialog.SaveFile
        nameFilters: ["CSV (*.csv)","JSON (*.json)"]
        onAccepted: {
            var file=win.localPath(selectedFile)
            if(!/\.(json|csv)$/i.test(file))file+=selectedNameFilter.index===1?".json":".csv"
            var error=backend.exportRows(JSON.stringify(win.rows),file)
            win.tell(error||"Экспорт завершён")
        }
    }
    Menu {
        id: rowMenu
        width: 300
        padding: 6
        background: Rectangle { radius: 8; color: win.raised; border.color: win.dividerStrong }
        component ItemAction: MenuItem {
            id: a
            implicitHeight: 37
            contentItem: UiText { text: a.text; color: a.enabled ? win.ink : win.muted; leftPadding: 9 }
            background: Rectangle { radius: 5; color: a.highlighted ? win.hover : "transparent" }
        }
        ItemAction { text: "Показать в Проводнике Windows";enabled: win.menuData.action!=="removed" && win.mode!=="errors";onTriggered:win.nativeOpen(win.menuData) }
        ItemAction { text: "Перейти к папке в индексе";onTriggered:win.locate(win.menuData,false) }
        ItemAction { text: "Копировать путь";onTriggered:win.copyText(win.menuData.path) }
        ItemAction { text: "Копировать имя";onTriggered:win.copyText(win.menuData.name) }
        MenuSeparator {}
        ItemAction { text: "Копировать объект";enabled:win.menuData.action!=="removed";onTriggered:win.copyFiles(false) }
        ItemAction { text: "Вырезать объект";enabled:win.menuData.action!=="removed";onTriggered:win.copyFiles(true) }
        ItemAction { text: "Вставить сюда";enabled:win.fileClipboard.paths.length>0 && win.menuData.kind===1;onTriggered:win.pasteFiles(win.menuData.path) }
        ItemAction { text: "Переименовать";enabled:win.menuData.action!=="removed";onTriggered:win.renameFile() }
        ItemAction { text: "Отправить в корзину";enabled:win.menuData.action!=="removed";onTriggered:win.trashFiles() }
        ItemAction { text:"Копировать прежний путь";visible:!!win.menuData.previous_path;height:visible ? 37 : 0;onTriggered:win.copyText(win.menuData.previous_path) }
    }
    function confirmScan(){if(!hasDb)runIndex("scan");else confirm.open()}
    Dialog {
        id: confirm
        title: "Перестроить индекс?"
        modal: true
        anchors.centerIn: parent
        width: Math.min(490,win.width-40)
        padding: 22
        background: Rectangle { color: win.raised;radius: 12;border.color: win.dividerStrong }
        header: UiText { text: confirm.title; font.pixelSize: 21;font.weight:Font.DemiBold;leftPadding:22;topPadding:20 }
        contentItem: ColumnLayout {
            spacing: 21
            UiText {
                Layout.fillWidth: true
                text: "В новый индекс войдут только выбранные диски и папки. После проверки программа сохранит резервную копию прежней базы и заменит её. Файлы на дисках останутся без изменений."
                wrapMode: Text.WordWrap
                color: win.muted
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                FlatButton {text:"Отмена";onClicked:confirm.close()}
                FlatButton {objectName:"confirm-scan";text:"Перестроить";primary:true;onClicked:{confirm.close();win.runIndex("scan")}}
            }
        }
    }
    Dialog {
        id: fileConfirm
        title: "Отправить в корзину?"
        modal: true
        anchors.centerIn: parent
        width: Math.min(510,win.width-40)
        padding: 22
        background: Rectangle { color: win.raised;radius: 12;border.color: win.dividerStrong }
        header: UiText { text:fileConfirm.title; font.pixelSize: 21;font.weight:Font.DemiBold;leftPadding:22;topPadding:20 }
        contentItem: ColumnLayout {
            spacing: 16
            UiText { Layout.fillWidth:true; text:"Выбранные объекты будут перемещены в Корзину Windows. Их можно будет восстановить стандартными средствами Windows."; wrapMode:Text.WordWrap;color:win.muted }
            UiText { Layout.fillWidth:true; text:win.fileTrashPaths.length===1?win.fileTrashPaths[0]:"Выбрано объектов · "+win.number(win.fileTrashPaths.length); elide:Text.ElideMiddle; color:win.ink; font.weight:Font.DemiBold }
            RowLayout { Layout.alignment:Qt.AlignRight
                FlatButton { text:"Отмена";onClicked:fileConfirm.close() }
                FlatButton { objectName:"trash-yes";text:"В корзину";glyph:"trash";danger:true;onClicked:{fileConfirm.close();win.startFileOperation({op:"trash",paths:win.fileTrashPaths})} }
            }
        }
    }
    Dialog {
        id: fileDialog
        title: fileDialogKind==="rename" ? "Переименовать" : "Новая папка"
        modal: true
        anchors.centerIn: parent
        width: Math.min(470,win.width-40)
        padding: 22
        background: Rectangle { color: win.raised;radius: 12;border.color: win.dividerStrong }
        header: UiText { text:fileDialog.title; font.pixelSize:21;font.weight:Font.DemiBold;leftPadding:22;topPadding:20 }
        contentItem: ColumnLayout {
            spacing:14
            UiText { Layout.fillWidth:true;color:win.muted;wrapMode:Text.WordWrap;text:fileDialogKind==="rename"?"Новое имя объекта":"Папка будет создана в текущем расположении" }
            Field { id:fileName; objectName:"item-name"; Layout.fillWidth:true; text:win.fileDialogName; onTextChanged:win.fileDialogName=text; Keys.onReturnPressed:win.commitFileDialog() }
            RowLayout { Layout.alignment:Qt.AlignRight
                FlatButton { text:"Отмена";onClicked:fileDialog.close() }
                FlatButton { text:fileDialogKind==="rename"?"Переименовать":"Создать";primary:true;onClicked:win.commitFileDialog() }
            }
        }
        onOpened:Qt.callLater(function(){fileName.forceActiveFocus();fileName.selectAll()})
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0
        Navigation {
            id: nav
            app: win
            Layout.preferredWidth: win.narrow ? 65 : 218
            Layout.fillHeight: true
        }
        Rectangle { Layout.fillHeight:true;implicitWidth:1;color:win.divider }
        ColumnLayout {
            spacing:0
            Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumWidth:0
            RowLayout {
                visible:win.mode!=="cleaner"&&win.mode!=="registry"
                Layout.fillWidth:true
                Layout.leftMargin:win.margin;Layout.rightMargin:win.margin
                Layout.topMargin:win.narrow?16:22
                Layout.bottomMargin:win.narrow?15:19
                spacing:10
                Field {
                    id: query
                    objectName: "query"
                    Layout.fillWidth:true
                    Layout.minimumWidth:100
                    implicitHeight:44
                    leftPadding:43;rightPadding:win.tight?42:78
                    placeholderText: win.mode==="tree" ? "Поиск в этой папке и подпапках" : (win.tight ? "Поиск по имени" : "Найти файл или папку по имени, расширению или маске")
                    Accessible.name: win.mode==="tree"?"Поиск в папке":"Поиск по индексу"
                    font.pixelSize:15
                    enabled:win.hasDb
                    onTextEdited:win.changedQuery()
                    onAccepted:win.findNow()
                    Keys.onDownPressed:function(event){if(win.listing&&win.rows.length){results.focusList();event.accepted=true}}
                    Keys.onEscapePressed:function(event){win.onEscapeKey();event.accepted=true}
                    Glyph { name:"find";ink: query.activeFocus?win.accent:win.muted; x:14;anchors.verticalCenter:parent.verticalCenter }
                    UiText {visible:!win.tight&&!query.text; anchors.right:parent.right;anchors.rightMargin:14;anchors.verticalCenter:parent.verticalCenter;
                        text:"Ctrl + K";font.pixelSize:12;color:win.faint}
                    FlatButton {
                        objectName:"clear-query"
                        visible:query.text.length>0
                        width:32;height:32
                        anchors.right:parent.right;anchors.rightMargin:6;anchors.verticalCenter:parent.verticalCenter
                        glyph:"close";hint:"Очистить запрос";subtle:true
                        onClicked:{query.clear();win.findNow();query.forceActiveFocus()}
                    }
                }
                FlatButton {
                    objectName:"filters"
                    glyph:"filters";text:win.tight?"":"Фильтры"
                    selected:win.showFilters||win.filtered
                    hint:"Параметры поиска"
                    enabled:win.hasDb
                    implicitHeight:44
                    onClicked:{
                        if(["overview","search","tree"].indexOf(win.mode)<0)win.go("overview")
                        win.showFilters=!win.showFilters
                    }
                }
                FlatButton {
                    objectName:"manual-refresh"
                    glyph:"refresh";hint:"Проверить изменения на дисках"
                    implicitHeight:44;enabled:win.hasDb&&!win.indexBusy
                    onClicked:win.runIndex("refresh")
                }
            }
            FilterStrip {
                app:win; visible:win.showFilters && ["overview","search","tree"].indexOf(win.mode)>=0
                Layout.fillWidth:true;Layout.leftMargin:win.margin;Layout.rightMargin:win.margin
                Layout.bottomMargin:14
            }
            Rectangle { Layout.fillWidth:true;implicitHeight:1;color:win.divider }
            Rectangle {
                visible:!!win.problem || !!win.indexError || win.stale && win.listing
                Layout.fillWidth:true
                implicitHeight:Math.max(40,issue.implicitHeight+12)
                color:win.control
                RowLayout {
                    anchors.fill:parent;anchors.leftMargin:win.margin;anchors.rightMargin:win.margin;spacing:10
                    Glyph {name:win.problem||win.indexError?"alert":"refresh";ink:win.problem||win.indexError?win.warn:win.accent;implicitWidth:17;implicitHeight:17}
                    UiText {id:issue;Layout.fillWidth:true;wrapMode:Text.Wrap; maximumLineCount:2; text:win.problem||win.indexError||"Индекс обновился. Доступны новые результаты." }
                    FlatButton {
                        text: win.indexError ? "К индексации" : win.problem ? "Повторить" : "Обновить"
                        visible:!win.indexError || win.mode!=="scan"
                        subtle:true
                        onClicked:{if(win.indexError)win.openScan();else{win.clearSelection();win.refresh()}}
                    }
                    FlatButton {glyph:"close";hint:"Закрыть";subtle:true;onClicked:{win.problem="";win.indexError="";win.stale=false}}
                }
            }
            Item {
                Layout.fillWidth:true;Layout.fillHeight:true;Layout.minimumWidth:0;Layout.minimumHeight:0
                clip:true
                OverviewPane { app:win;anchors.fill:parent;visible:win.mode==="overview" && win.hasDb }
                ResultsPane { id:results;app:win;anchors.fill:parent;visible:win.listing && win.hasDb }
                RegistryPane { id:registry;app:win;anchors.fill:parent;visible:win.mode==="registry" }
                CleanerPane { id:cleaner;app:win;anchors.fill:parent;visible:win.mode==="cleaner" && win.hasDb }
                ScanPane { app:win;anchors.fill:parent;visible:win.mode==="scan" }
                SettingsPane { app:win;anchors.fill:parent;visible:["settings","diagnostics","mcp"].indexOf(win.mode)>=0 }
                Column {
                    visible:!win.hasDb && (win.listing||win.mode==="overview"||win.mode==="cleaner")
                    anchors.centerIn:parent
                    spacing:14
                    UiText {text:win.indexBusy?"Идёт первая индексация":"Индекс ещё не создан";font.pixelSize:20;font.weight:Font.DemiBold;anchors.horizontalCenter:parent.horizontalCenter}
                    FlatButton {text:"К индексации";onClicked:win.openScan();primary:true;anchors.horizontalCenter:parent.horizontalCenter}
                }
            }
            Rectangle { Layout.fillWidth:true;implicitHeight:1;color:win.divider }
            RowLayout {
                Layout.fillWidth:true
                Layout.leftMargin:win.margin;Layout.rightMargin:win.margin
                Layout.preferredHeight:36
                spacing:9
                Rectangle {
                    width:7;height:7;radius:4
                    color:win.indexError?win.bad:win.paused?win.warn:win.indexBusy?win.blue:win.autoWatching?win.accent:win.faint
                }
                UiText {
                    text:win.activity
                    font.pixelSize:12
                    color:win.indexError?win.bad:win.muted
                    Layout.maximumWidth:210
                    MouseArea {anchors.fill:parent;cursorShape:Qt.PointingHandCursor;onClicked:win.openScan()}
                }
                UiText {
                    Layout.fillWidth:true
                    font.pixelSize:12;color:win.faint
                    text:win.indexBusy && win.state.stats ? win.state.stats.current || "" :
                        win.state.completed ? "·  "+win.when(win.state.completed,"HH:mm:ss") :
                        win.summary.meta && win.summary.meta.checked_at ? "·  "+win.when(win.summary.meta.checked_at) : ""
                    elide:Text.ElideMiddle
                }
                UiText { text:win.busy ? "Чтение…" : win.listing && win.latency>=0 ? win.latency+" мс" : ""; color:win.muted;font.pixelSize:12 }
                UiText {
                    visible:win.hasDb&&!win.tight
                    text:win.summaryBusy&&!win.summary.rows.length?"Загрузка…":win.number(win.totals.files)+" файлов"
                    color:win.muted;font.pixelSize:12
                }
            }
        }
    }
    Rectangle {
        z:100
        visible:!!win.notice && !registry.dialogOpen && !cleaner.dialogOpen && !fileDialog.visible && !fileConfirm.visible
        anchors.horizontalCenter:parent.horizontalCenter
        anchors.bottom:parent.bottom;anchors.bottomMargin:win.height<610?2:48
        width:Math.min(win.width-100,toast.implicitWidth+36)
        height:toast.implicitHeight+(win.height<610?12:22)
        radius:9;color:win.raised;border.color:win.dividerStrong
        UiText {id:toast;text:win.notice;wrapMode:Text.Wrap;width:parent.width-36;anchors.centerIn:parent}
    }
}
