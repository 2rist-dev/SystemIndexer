import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import QtQuick.Dialogs
import QtCore
import SystemIndexer
ApplicationWindow {


 component ThemedBar: ScrollBar { implicitWidth:12; implicitHeight:12; contentItem: Rectangle { radius:5; color:parent.pressed?"#6998c7":win.dark?"#687586":"#8795a6" } background:Rectangle{color:win.surface;radius:5} }
 component ThemedCombo: ComboBox { id:combo; implicitWidth:125; contentItem:Text{text:parent.displayText;color:win.ink;verticalAlignment:Text.AlignVCenter;leftPadding:8;rightPadding:22} background:Rectangle{color:win.control;radius:5;border.color:win.alternate} indicator:Text{x:parent.width-20;y:(parent.height-height)/2;text:"▾";color:win.ink} delegate:ItemDelegate{required property string modelData;width:combo.width;text:modelData;contentItem:Text{text:parent.text;color:win.ink;verticalAlignment:Text.AlignVCenter} background:Rectangle{color:parent.highlighted?win.alternate:win.surface}} popup:Popup{y:parent.height;width:parent.width;implicitHeight:contentItem.implicitHeight;padding:2;background:Rectangle{color:win.surface;border.color:win.alternate;radius:5} contentItem:ListView{implicitHeight:contentHeight;model:combo.delegateModel;currentIndex:combo.highlightedIndex;clip:true}} }
 component ThemedField: TextField { color:win.ink; placeholderTextColor:win.dark?"#aab5c4":"#536174"; selectionColor:"#397dc4"; selectedTextColor:"white"; implicitHeight:36; background:Rectangle{color:win.surface;radius:5;border.color:parent.activeFocus?"#397dc4":win.alternate} }
 component ThemedSpin: SpinBox {
   id: spin
   editable: true
   implicitWidth: 112; implicitHeight: 36
   leftPadding: 8; rightPadding: 30
   contentItem: TextInput {
     text: spin.displayText; color: win.ink
     font: spin.font; selectByMouse: true; readOnly: !spin.editable
     validator: spin.validator; inputMethodHints: Qt.ImhDigitsOnly
     horizontalAlignment: Qt.AlignLeft; verticalAlignment: Qt.AlignVCenter
     selectionColor: "#397dc4"; selectedTextColor: "white"
     clip: true
   }
   background: Rectangle { radius: 5; color: win.surface; border.color: spin.activeFocus ? "#397dc4" : win.alternate }
   up.indicator: Rectangle {
     x: spin.width - width - 3; y: 3; width: 24; height: (spin.height - 7)/2; radius: 3
     color: spin.up.pressed ? "#397dc4" : win.control
     Text { anchors.centerIn: parent; text: "+"; color: win.ink }
   }
   down.indicator: Rectangle {
     x: spin.width - width - 3; y: spin.height - height - 3; width: 24; height: (spin.height - 7)/2; radius: 3
     color: spin.down.pressed ? "#397dc4" : win.control
     Text { anchors.centerIn: parent; text: "−"; color: win.ink }
   }
 }
 component ThemedArea: TextArea { color:win.ink; placeholderTextColor:win.dark?"#aab5c4":"#536174"; selectionColor:"#397dc4"; selectedTextColor:"white"; background:Rectangle{color:win.surface;radius:5;border.color:win.alternate} }
 component ThemedCheck: CheckBox {
   id: check
   implicitHeight: 36
   implicitWidth: Math.max(60, contentItem.implicitWidth + 40)
   padding: 4
   spacing: 8
   background: Item {}
   indicator: Rectangle {
     x: check.leftPadding
     y: Math.round((check.height - height) / 2)
     width: 22; height: 22; radius: 4
     color: check.checkState !== Qt.Unchecked ? "#285b91" : win.surface
     border.color: check.activeFocus ? "#91caff" : (check.checked ? "#285b91" : win.ink)
     opacity: check.enabled ? 1 : 0.45
     Rectangle {
       visible: check.checkState === Qt.Checked
       x: 5; y: 10; width: 7; height: 2; radius: 1
       color: "white"; rotation: 45; transformOrigin: Item.Left
     }
     Rectangle {
       visible: check.checkState === Qt.Checked
       x: 9; y: 14; width: 11; height: 2; radius: 1
       color: "white"; rotation: -48; transformOrigin: Item.Left
     }
     Rectangle {
       visible: check.checkState === Qt.PartiallyChecked
       anchors.centerIn: parent; width: 12; height: 2; radius: 1; color: "white"
     }
   }
   contentItem: Text {
     text: check.text; color: win.ink; font: check.font
     opacity: check.enabled ? 1 : 0.45
     leftPadding: check.indicator.width + check.spacing
     verticalAlignment: Text.AlignVCenter
   }
 }


 component DarkButton: Button {
   implicitHeight: 36
   contentItem: Text { text: parent.text; font: parent.font; color: parent.enabled ? (parent.highlighted || parent.down || parent.hovered ? "#ffffff" : win.ink) : "#8993a2"; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight }
   background: Rectangle { radius: 6; color: !parent.enabled ? win.surface : parent.down ? "#284d75" : parent.highlighted ? "#285b91" : parent.hovered ? "#465568" : win.control; border.color: parent.activeFocus ? "#91caff" : "#4a5666" }
 }
 id: win; visible:true; width:1200; height:760; minimumWidth:760; minimumHeight:500; title:"SystemIndexer " + backend.version()
 color:canvas; font.pixelSize:15
 palette.window:canvas; palette.mid:alternate; palette.dark:control; palette.light:surface; palette.placeholderText:dark?"#aab5c4":"#536174"; palette.windowText:ink; palette.base:surface; palette.alternateBase:alternate; palette.text:ink; palette.button:control; palette.buttonText:ink; palette.highlight:"#397dc4"; palette.highlightedText:"white"
 property var mapRows:[]
 property bool pendingPage:false
 property var menuRow:({})
  function switchPage(m){if(mode===m)return;clearSelection();mode=m;offset=0;baseOffset=0;loadingMore=false;moreRows=true;pendingSearch=false;rows=[];list.positionViewAtBeginning();if(busy){if(job==="scan"||job==="discover"||job==="optimize"){pendingPage=true;return}backend.cancelRead();busy=false}refresh()}
 function wheelScroll(view,delta){var v=view.verticalVelocity;var target=-delta*16; if(v*target<0){view.cancelFlick();v=0} view.flick(0,-Math.max(-6500,Math.min(6500,target+v*0.65)))}
 function openNative(r){var e=backend.openNative(r.path||"",r.kind===1);if(e.length)note(e)}
 component RowAction: MenuItem { id: action; implicitHeight:38; contentItem:Text{text:action.text;color:action.enabled?win.ink:"#8993a2";verticalAlignment:Text.AlignVCenter;leftPadding:12} background:Rectangle{radius:4;color:action.highlighted?win.alternate:win.surface} }
 Menu{id:rowMenu;width:310;padding:5;background:Rectangle{color:win.surface;border.color:win.alternate;radius:6} RowAction{text:"Открыть в проводнике Windows";enabled:!!menuRow.path;onTriggered:openNative(menuRow)} RowAction{text:"Перейти к расположению в индексе";enabled:!!menuRow.path&&!busy;onTriggered:locate(menuRow)} RowAction{text:"Копировать путь";enabled:!!menuRow.path;onTriggered:{clipboard.text=menuRow.path;clipboard.selectAll();clipboard.copy()}} }

 property bool pendingSearch:false
 property bool scoped: mode==="tree" && folderSearch.text.trim().length>0
 property bool loadingMore:false
 property bool moreRows:true
 property int baseOffset:0
 property int maxBuffered:1200
 property bool pagedMode:["advanced","sizes","empty","duplicate_candidates","tree","errors","tools"].indexOf(mode)>=0
 function queueSearch(){if(mode!=="advanced"&&mode!=="tree")return;pendingSearch=true;searchDelay.restart()}
 function resetSearch(){if(busy){if(job==="scan"||job==="discover"||job==="optimize"){pendingSearch=true;return}backend.cancelRead();busy=false}pendingSearch=false;offset=0;baseOffset=0;loadingMore=false;moreRows=true;rows=[];refresh()}
 Timer{id:searchDelay;interval:280;onTriggered:resetSearch()}
 property bool prependPage:false
 property real requestStarted:0
 property real lastLatency:0
 function more(){if(!prefs.database||!pagedMode||busy||!moreRows||pendingSearch)return;prependPage=false;loadingMore=true;offset=baseOffset+rows.length;refresh()}
 function previous(){if(!pagedMode||busy||baseOffset<=0)return;prependPage=true;loadingMore=true;offset=Math.max(0,baseOffset-prefs.pageSize);refresh()}
 function locate(r){folderSearch.text="";if(!r.path)return;if(busy){if(job!=="tree"&&job!=="advanced")return;backend.cancelRead();busy=false;}var path=r.path;if(r.kind!==1){var k=Math.max(path.lastIndexOf("\\"),path.lastIndexOf("/"));if(k<0)return;path=path.substring(0,k+1)}mode="tree";history=[];forwardHistory=[];parentId="";addressRequest=path;offset=0;baseOffset=0;loadingMore=false;refresh()}

 property var ancestors:[]
 property string addressRequest:""
 property alias sortKey:prefs.sortKey
 property alias ascending:prefs.ascending
 property string selectedPath:""
 property var selectedPaths: ({})
 function selectRow(path, multi){var next=multi?Object.assign({},selectedPaths):({});if(multi&&next[path])delete next[path];else if(path)next[path]=true;selectedPaths=next;selectedPath=path}
 function clearSelection(){selectedPaths=({});selectedPath=""}
 property alias nameWidth:prefs.nameWidth
 property real sizeWidth:110
 property real dateWidth:120
 property real effectiveNameWidth:Math.max(80, Math.min(nameWidth, list.width - sizeWidth - (mode==="tree"?dateWidth:0) - 100))
 property real columnGap:6
 property real mapZoom:1
 property int scanTick:0
 property bool paused:false
 property bool scanning: busy && job === "scan"
 property bool reading: busy && job !== "scan"
 property string scanStats:""
 property var driveList:[]
 property string activeScanPath:""
 property bool dark: prefs.dark
 property color surface: dark ? "#292f39" : "#ffffff"
 property color ink: dark ? "#edf1f7" : "#202631"
 property color canvas: dark ? "#20242b" : "#eef1f6"
 property color alternate: dark ? "#303744" : "#e5eaf1"
 property color control: dark ? "#353d49" : "#dce3ed"
 property var forwardHistory: []
 property string mode:"overview"; property int offset:0; property bool busy:false; property var rows:[]; property var history:[]; property string parentId:""; property string job:""; property string logText:""; property bool mapVisible:true
 property var pages:["overview","disks","advanced","sizes","empty","duplicate_candidates","verified_duplicates","disk_analysis","tree","scan","errors","tools","diagnostics","settings"]
 property var titles:["Обзор","Диски","Поиск","Крупные файлы","Пустые папки","Кандидаты в дубликаты","Проверка содержимого (лимит)","Анализ дисков","Проводник","Сканирование","Ошибки","Инструменты","Диагностика","Настройки"]
 Settings {id:prefs; location: "file:///G:/SystemScaner/Data/settings.ini"; property string database:""; property int pageSize:200; property bool dark:true; property int workers:8; property int batch:4096; property string sortKey:"size"; property bool ascending:false; property real nameWidth:220; property bool foldersFirst:true; property string exclusions:""}
 TextEdit{id:clipboard;visible:false}
 Backend{id:backend}
 Backend{id:mapBackend}
 property bool mapBusy:false
 property string mapParent:""
 function requestMap(){mapBackend.cancelRead();mapBusy=false;mapRows=[];if(mode!=="tree"||scoped||!mapVisible||!prefs.database)return;mapParent=parentId;mapBusy=true;mapBackend.start(prefs.database,"treemap",JSON.stringify({parent:parentId}),0,1)}
 Timer{interval:80;running:mapBusy;repeat:true;onTriggered:{var raw=mapBackend.poll();if(!raw.length)return;mapBusy=false;try{var v=JSON.parse(raw);if(!v.error&&mode==="tree"&&parentId===mapParent&&!scoped)mapRows=v.map||[]}catch(e){note(String(e))}}}

 function note(s){status.text=s;var line=new Date().toLocaleString()+"  "+s;logText=(logText+line+"\n").slice(-60000);backend.log(line)}
 function run(m,p,t){if(busy)return;if(m!=="tree"){mapBackend.cancelRead();mapBusy=false;}job=m;busy=true;requestStarted=Date.now();status.text=("Выполняется: "+(m==="scan"?"индексация":m==="discover"?"поиск базы":"чтение базы"));backend.start(p,m,t,offset,prefs.pageSize)}
 function refresh(){if(!prefs.database||mode==="settings"||mode==="scan")return;run(mode,prefs.database,mode==="tree"?JSON.stringify({parent:parentId,address:addressRequest,sort:sortKey,ascending:ascending,filter:folderSearch.text.trim(),kind:treeKind.currentIndex-1,min:Math.round(Number(treeMin.text||0)*1048576),max:Math.round(Number(treeMax.text||0)*1048576),ext:treeExt.text.trim(),foldersFirst:prefs.foldersFirst,map:mapVisible}):mode==="advanced"?JSON.stringify({name:search.text,ext:ext.text,min:Math.round(Number(minimum.text||0)*1048576),kind:kind.currentIndex-1,path:pathFilter.text,max:Math.round(Number(maximum.text||0)*1048576)}):"")}
 function tileMap(items,w,h) {
   if (!items.length || w<=0 || h<=0) return []
   var total=items.reduce(function(a,r){return a+Math.max(0,Number(r.bytes)||0)},0)
   var floor=Math.min(3600,w*h/items.length*0.75), rest=w*h-floor*items.length
   var nodes=items.map(function(r,i){return {r:r,i:i,a:floor+rest*(total?Math.max(0,Number(r.bytes)||0)/total:1/items.length)}})
   nodes.sort(function(a,b){return b.a-a.a})
   var out=[]
   function split(ns,x,y,ww,hh){
     if(ns.length===1){out.push({r:ns[0].r,i:ns[0].i,x:x,y:y,w:ww,h:hh});return}
     var sum=ns.reduce(function(a,n){return a+n.a},0), k=1, part=ns[0].a
     while(k<ns.length-1 && Math.abs(sum/2-part-ns[k].a)<Math.abs(sum/2-part)){part+=ns[k].a;k++}
     var f=part/sum
     if(ww>=hh){split(ns.slice(0,k),x,y,ww*f,hh);split(ns.slice(k),x+ww*f,y,ww*(1-f),hh)}
     else{split(ns.slice(0,k),x,y,ww,hh*f);split(ns.slice(k),x,y+hh*f,ww,hh*(1-f))}
   }
   split(nodes,0,0,w,h);return out
 }
 function bytes(n){var u=["Байт","КБ","МБ","ГБ","ТБ","ПБ","ЭБ"],i=0;n=Number(n)||0;while(n>=1024&&i<u.length-1){n/=1024;i++}return n.toFixed(i?2:0)+" "+u[i]}
 function localPath(url){var p=decodeURIComponent(url.toString().replace(/^file:\/\//,""));return /^\/[A-Za-z]:/.test(p)?p.substring(1):p}
 property var scrollPositions: ({})
 function rememberScroll(){if(mode!=="tree"||scoped)return;var key=JSON.stringify([parentId,sortKey,ascending,treeKind.currentIndex,treeMin.text,treeMax.text,treeExt.text,prefs.foldersFirst]);var copy=Object.assign({},scrollPositions);if(Object.keys(copy).length>=128)delete copy[Object.keys(copy)[0]];copy[key]={offset:baseOffset+Math.floor(Math.max(0,list.contentY)/(prefs.pageSize*38))*prefs.pageSize,y:list.contentY% (prefs.pageSize*38)};scrollPositions=copy}
 function restoreScroll(){var key=JSON.stringify([parentId,sortKey,ascending,treeKind.currentIndex,treeMin.text,treeMax.text,treeExt.text,prefs.foldersFirst]);var p=scrollPositions[key];offset=p?p.offset:0;baseOffset=offset;restoreY=p?p.y:0}
 property real restoreY: -1
 FileDialog{id:exportDialog;fileMode:FileDialog.SaveFile;nameFilters:["CSV (*.csv)","JSON (*.json)"];onAccepted:{var err=backend.exportRows(JSON.stringify(rows),localPath(selectedFile));note(err.length?err:"Экспорт завершён")}}
 function enter(r){if(r.kind!==1)return;if(busy){if(job!=="tree")return;backend.cancelRead();busy=false;loadingMore=false;}rememberScroll();folderSearch.text="";forwardHistory=[];history=history.concat([parentId]);parentId=String(r.id);restoreScroll();mapRows=[];refresh()}
 Component.onCompleted:{prefs.database="";run("discover","","")}
 Timer{interval:40;running:busy;repeat:true;onTriggered:{if(job==="scan" && (++scanTick % 6 === 0)){var pr=backend.progress().split(",");if(pr.length===5)scanStats="Файлы: "+pr[0]+" | Папки: "+pr[1]+" | Ошибки: "+pr[2]+" | "+bytes(pr[3])+" | "+Math.round(Number(pr[0])/Math.max(1,Number(pr[4])))+" файлов/с";}var s=backend.poll();if(!s.length)return;busy=false;lastLatency=Date.now()-requestStarted;try{var v=JSON.parse(s);if(v.error){loadingMore=false;addressRequest="";paused=false;note("Ошибка: "+v.error);return}if(job==="drives"){driveList=v.drives||[];}else if(job==="discover"){prefs.database=v.new_path||"";if(v.exists)refresh();else note("Индекс отсутствует. Начните сканирование.")}else if(job==="scan"){paused=false;if(v.status==="cancelled"){note("Сканирование отменено. Предыдущий индекс сохранён")}else{mode="overview";offset=0;refresh()}}else{if(!pendingPage&&(job===mode||job==="optimize")&&!((job==="advanced"||job==="tree")&&pendingSearch)){var incoming=v.rows||[];moreRows=incoming.length===prefs.pageSize;if(loadingMore&&prependPage){var merged=incoming.concat(rows);var oldPos=list.contentY;var hadMore=moreRows;rows=merged.slice(0,maxBuffered);baseOffset=offset;moreRows=hadMore||merged.length>maxBuffered;list.contentY=oldPos+incoming.length*38;prependPage=false}else if(loadingMore){var combined=rows.concat(incoming);var drop=Math.max(0,combined.length-maxBuffered);var oldY=list.contentY;rows=combined.slice(drop);baseOffset+=drop;list.contentY=Math.max(0,oldY-drop*38)}else{rows=incoming;baseOffset=offset;if(restoreY>=0){var y=restoreY;restoreY=-1;Qt.callLater(function(){list.contentY=Math.max(0,Math.min(y,list.contentHeight-list.height))})}}loadingMore=false;}if(job==="tree"&&mode==="tree"&&!pendingPage){ancestors=v.ancestors||[];parentId=v.parent||"";address.text=v.address||"";addressRequest="";if(!loadingMore&&(offset===0||mapParent!==parentId))requestMap();}status.text=v.summary||("Записей в памяти: "+rows.length)}}catch(e){note(String(e))}finally{if(pendingPage&&!busy){pendingPage=false;offset=0;refresh()}else if(pendingSearch&&(mode==="advanced"||mode==="tree"))searchDelay.restart()}}}
 ColumnLayout{anchors.fill:parent;anchors.margins:14;spacing:12
 RowLayout{Layout.fillWidth:true;Label{Layout.fillWidth:true;text:prefs.database||"Data/index.sqlite";elide:Text.ElideMiddle}DarkButton{text:"Обновить";enabled:!busy;onClicked:refresh()}}
 RowLayout{Layout.fillWidth:true;Layout.fillHeight:true;spacing:14
 Rectangle{Layout.preferredWidth:win.width<900?160:220;Layout.minimumWidth:Layout.preferredWidth;Layout.maximumWidth:Layout.preferredWidth;Layout.fillHeight:true;color:win.surface;radius:10
 ColumnLayout{anchors.fill:parent;anchors.margins:10;spacing:6;Label{text:"SystemIndexer";font.pixelSize:19;font.bold:true;Layout.bottomMargin:12}
 Repeater{model:win.pages;delegate:DarkButton{required property string modelData;required property int index;Layout.fillWidth:true;Layout.preferredHeight:40;text:win.titles[index];highlighted:mode===modelData;enabled:true;onClicked:switchPage(modelData)}}Item{Layout.fillHeight:true}}}
 ColumnLayout{Layout.fillWidth:true;Layout.fillHeight:true;spacing:10
 RowLayout{visible:mode==="diagnostics";DarkButton{text:"Проверить базу";enabled:!busy;onClicked:refresh()}DarkButton{text:"Оптимизировать индексы";enabled:!busy&&prefs.database.length>0;onClicked:run("optimize",prefs.database,"")}}
 Label{text:titles[pages.indexOf(mode)];font.pixelSize:27;font.bold:true}
 RowLayout{visible:mode==="advanced";Layout.fillWidth:true;ThemedField{id:search;onTextEdited:queueSearch();Layout.fillWidth:true;placeholderText:"Имя файла";onAccepted:resetSearch()}ThemedField{id:ext;onTextEdited:queueSearch();Layout.preferredWidth:90;placeholderText:".exe"}ThemedField{id:minimum;onTextEdited:queueSearch();Layout.preferredWidth:90;placeholderText:"Мин. МБ";validator:DoubleValidator{bottom:0}}ThemedCombo{id:kind;onActivated:queueSearch();model:["Все","Файлы","Папки","Ссылки"]}DarkButton{text:"Найти";onClicked:resetSearch()}}
 RowLayout{visible:mode==="advanced";Layout.fillWidth:true;ThemedField{id:pathFilter;onTextEdited:queueSearch();Layout.fillWidth:true;placeholderText:"Часть полного пути"}ThemedField{id:maximum;onTextEdited:queueSearch();Layout.preferredWidth:130;placeholderText:"Макс. МБ";validator:DoubleValidator{bottom:0}}}
 RowLayout{visible:mode==="tree";DarkButton{text:"Назад";enabled:!busy&&history.length>0;onClicked:{rememberScroll();forwardHistory=forwardHistory.concat([parentId]);parentId=history[history.length-1];history=history.slice(0,-1);restoreScroll();refresh()}}DarkButton{text:"Вперёд";enabled:!busy&&forwardHistory.length>0;onClicked:{rememberScroll();history=history.concat([parentId]);parentId=forwardHistory[forwardHistory.length-1];forwardHistory=forwardHistory.slice(0,-1);restoreScroll();refresh()}}DarkButton{text:"Корень";enabled:!busy;onClicked:{parentId="";history=[];forwardHistory=[];offset=0;refresh()}}ThemedField{id:address;Layout.fillWidth:true;placeholderText:"Все тома / введите путь";onAccepted:{if(!busy){history=history.concat([parentId]);forwardHistory=[];addressRequest=text;offset=0;refresh()}}}ThemedCheck{text:"Карта размеров";checked:mapVisible;onToggled:{mapVisible=checked;requestMap()}}}
 RowLayout{visible:mode==="tree";Layout.fillWidth:true;ThemedField{id:folderSearch;Layout.fillWidth:true;placeholderText:"Поиск в текущей папке и подпапках: navmeshes.rpf, *.exe";onTextEdited:queueSearch();onAccepted:resetSearch()}DarkButton{text:"Очистить";onClicked:{folderSearch.text="";resetSearch()}}}
 RowLayout{visible:mode==="tree";Layout.fillWidth:true;DarkButton{text:"Все тома";enabled:!busy;onClicked:{parentId="";offset=0;refresh()}}Repeater{model:ancestors;delegate:DarkButton{required property var modelData;text:modelData.name;enabled:!busy;onClicked:{history=history.concat([parentId]);parentId=String(modelData.id);offset=0;refresh()}}}Item{Layout.fillWidth:true}}
 RowLayout{visible:mode==="tree"&&mapVisible&&!scoped;Label{text:"Масштаб карты"}Slider{background:Rectangle{x:parent.leftPadding;y:parent.topPadding+parent.availableHeight/2-2;width:parent.availableWidth;height:4;radius:2;color:win.alternate} handle:Rectangle{x:parent.leftPadding+parent.visualPosition*(parent.availableWidth-width);y:parent.topPadding+(parent.availableHeight-height)/2;width:16;height:16;radius:8;color:"#397dc4"} from:1;to:4;value:mapZoom;onMoved:mapZoom=value}Label{text:Math.round(mapZoom*100)+"%"}}
 Rectangle {
   visible:mode==="tree"&&mapVisible&&!scoped
   Layout.fillWidth:true
   Layout.preferredHeight:Math.max(220,Math.min(420,win.height*0.38))
   color:win.surface;radius:8;clip:true
   Flickable {
     id:mapScroll;maximumFlickVelocity:4500;flickDeceleration:1800;anchors.fill:parent;anchors.margins:4;clip:true
     contentWidth:width;contentHeight:Math.max(height*mapZoom,Math.ceil(mapRows.length*3600/Math.max(1,contentWidth)))
     ScrollBar.vertical:ThemedBar{}
     ScrollBar.horizontal:ThemedBar{}
     Item {
       width:mapScroll.contentWidth;height:mapScroll.contentHeight
       Repeater {
         model:win.mapVisible && win.mode==="tree" && !win.scoped ? win.tileMap(win.mapRows,mapScroll.contentWidth,mapScroll.contentHeight) : []
         delegate:Rectangle {
           id:tile;required property var modelData
           x:modelData.x;y:modelData.y;width:modelData.w;height:modelData.h
           color:["#365e89","#476b66","#65558b","#936b48","#426d88","#80546d"][modelData.i%6]
           border.color:hoverArea.containsMouse||selectedPath===modelData.r.path?"#ffffff":win.canvas;border.width:hoverArea.containsMouse?2:1;clip:true
           Text {anchors.fill:parent;anchors.margins:5;visible:tile.width>=38&&tile.height>=20;color:"white";font.pixelSize:12;wrapMode:Text.WrapAnywhere;elide:Text.ElideRight;text:tile.modelData.r.name+(tile.height>=42?"\n"+win.bytes(tile.modelData.r.bytes):"")}
           MouseArea {id:hoverArea;anchors.fill:parent;hoverEnabled:true;cursorShape:tile.modelData.r.kind===1?Qt.PointingHandCursor:Qt.ArrowCursor;onPositionChanged:function(mouse){var p=mapToItem(mapScroll,mouse.x,mouse.y);mapHover.x=Math.max(0,Math.min(mapScroll.width-mapHover.width,p.x+12));mapHover.y=Math.max(0,Math.min(mapScroll.height-mapHover.height,p.y+12));mapHover.info=tile.modelData.r} onEntered:{mapHover.info=tile.modelData.r} onExited:{mapHover.info=null} onClicked:{mapHover.info=null;selectedPath=tile.modelData.r.path;win.enter(tile.modelData.r)}}
         }
       }
     }
   }
   Rectangle{id:mapHover;parent:mapScroll;z:100;property var info:null;visible:info!==null;width:Math.min(340,mapScroll.width);height:hoverText.implicitHeight+16;color:win.surface;border.color:win.ink;radius:5;Text{id:hoverText;anchors.fill:parent;anchors.margins:8;color:win.ink;wrapMode:Text.WrapAnywhere;text:mapHover.info?mapHover.info.name+"\n"+win.bytes(mapHover.info.bytes)+"\n"+mapHover.info.path:""}}
 }
 Label {visible:mode==="tree"&&mapVisible&&!scoped;text:"Карта 200 крупнейших объектов • малые блоки увеличены для видимости";font.pixelSize:12}

 Label{visible:mode==="overview";text:{var f=0,d=0,b=0;for(var i=0;i<rows.length;i++){f+=rows[i].files||0;d+=rows[i].dirs||0;b+=rows[i].bytes||0}return "Файлы: "+f+"     Папки: "+d+"     Размер: "+bytes(b)}
 font.pixelSize:19}
 ColumnLayout{visible:mode==="scan";Layout.fillWidth:true;Label{text:"Обновление единого индекса. Предыдущая база сохраняется до успешного завершения.";wrapMode:Text.WordWrap;Layout.fillWidth:true}DarkButton{text:"Обнаружить диски";enabled:!busy;onClicked:run("drives","","")}
 Flow{Layout.fillWidth:true;spacing:8;Repeater{model:driveList;delegate:ThemedCheck{required property string modelData;text:modelData;checked:roots.text.split("\n").indexOf(modelData)>=0;enabled:!busy;onToggled:{var a=roots.text.split("\n").filter(function(x){return x.length>0&&x!==modelData});if(checked)a.push(modelData);roots.text=a.join("\n")}}}}
 RowLayout{Label{text:"Потоки"}ThemedSpin{from:1;to:64;value:prefs.workers;enabled:!busy;onValueModified:prefs.workers=value}Label{text:"Размер пакета SQLite"}ThemedSpin{from:128;to:65536;stepSize:128;value:prefs.batch;enabled:!busy;onValueModified:prefs.batch=value}} Label{text:"Корни сканирования (по одному на строку; пусто — все тома)"}ScrollView{Layout.fillWidth:true;Layout.preferredHeight:Math.max(76,Math.min(220,roots.contentHeight+roots.topPadding+roots.bottomPadding+4));clip:true;ScrollBar.vertical:ThemedBar{}
ScrollBar.horizontal.policy:ScrollBar.AlwaysOff;ThemedArea{id:roots;enabled:!busy;wrapMode:Text.WrapAnywhere;placeholderText:"C:\\"}}Label{text:"Исключения: абсолютные пути, по одному на строку"}ThemedArea{id:excludePaths;text:prefs.exclusions;onTextChanged:prefs.exclusions=text;enabled:!busy;Layout.fillWidth:true;Layout.preferredHeight:65} CheckBox{id:checkpointMode;text:"Сохранять очередь на диске";checked:true;enabled:!busy} DarkButton{text:"Возобновить сохранённое сканирование";enabled:!busy&&prefs.database.length>0;onClicked:{paused=false;scanStats="";run("scan",prefs.database,JSON.stringify({resume:true,workers:prefs.workers,exclude:excludePaths.text,batch:prefs.batch}))}} DarkButton{text:"Обновить индекс";enabled:!busy&&prefs.database.length>0;onClicked:{paused=false;scanStats="";run("scan",prefs.database,JSON.stringify({incremental:true,exclude:excludePaths.text}))}} DarkButton{text:"Начать сканирование";enabled:!busy&&prefs.database.length>0;onClicked:{activeScanPath=prefs.database;paused=false;scanStats="";run("scan",activeScanPath,JSON.stringify({roots:roots.text,workers:prefs.workers,batch:prefs.batch,checkpoint:checkpointMode.checked||excludePaths.text.trim().length>0,exclude:excludePaths.text}))}}
 RowLayout{DarkButton{text:paused?"Продолжить":"Пауза";enabled:busy&&job==="scan";onClicked:{var e=backend.control(paused?"resume":"pause");if(e.length)note(e);else paused=!paused}}DarkButton{text:"Отменить";enabled:busy&&job==="scan";onClicked:{var e=backend.control("cancel");if(e.length)note(e);else note("Запрошена отмена")}}}
 Label{text:reading?"Выполняется чтение базы (до 45 секунд)":!prefs.database.length?"Подготовка индекса":scanning?"Индексация запущена":"Готово к запуску";Layout.fillWidth:true;wrapMode:Text.WordWrap}
 Label{text:scanStats;Layout.fillWidth:true;wrapMode:Text.WordWrap}
 }
 RowLayout{visible:mode==="settings";ThemedCheck{text:"Тёмная тема";checked:prefs.dark;onToggled:prefs.dark=checked}Label{text:"Записей на странице"}ThemedSpin{from:25;to:1000;value:prefs.pageSize;onValueModified:prefs.pageSize=value}}
 RowLayout{visible:mode==="tree"&&!scoped;Layout.fillWidth:true;ThemedCombo{id:treeKind;model:["Все","Файлы","Папки","Ссылки"]}ThemedField{id:treeExt;placeholderText:".ext";Layout.preferredWidth:100}ThemedField{id:treeMin;placeholderText:"Мин. МБ";Layout.preferredWidth:90;validator:DoubleValidator{bottom:0}}ThemedField{id:treeMax;placeholderText:"Макс. МБ";Layout.preferredWidth:90;validator:DoubleValidator{bottom:0}}ThemedCheck{text:"Папки сверху";checked:prefs.foldersFirst;onToggled:prefs.foldersFirst=checked}DarkButton{text:"Применить";enabled:!busy;onClicked:{offset=0;refresh()}}DarkButton{text:"Сброс";enabled:!busy;onClicked:{treeKind.currentIndex=0;treeExt.text="";treeMin.text="";treeMax.text="";offset=0;refresh()}}}
 RowLayout{visible:mode!=="settings"&&mode!=="scan";Layout.fillWidth:true;Layout.leftMargin:7;Layout.rightMargin:19;spacing:columnGap;DarkButton{text:"Имя / том"+(mode==="tree"&&sortKey==="name"?(ascending?" ↑":" ↓"):"");enabled:mode==="tree"&&!busy;Layout.minimumWidth:effectiveNameWidth;Layout.preferredWidth:effectiveNameWidth;Layout.maximumWidth:effectiveNameWidth;onClicked:if(mode==="tree"&&!busy){ascending=sortKey==="name"?!ascending:true;sortKey="name";offset=0;refresh()}}Rectangle{Layout.minimumWidth:5;Layout.preferredWidth:5;Layout.maximumWidth:5;height:28;color:win.alternate;MouseArea{anchors.fill:parent;cursorShape:Qt.SplitHCursor;property real startX;onPressed:startX=mapToItem(win.contentItem,mouse.x,0).x;onPositionChanged:if(pressed){var x=mapToItem(win.contentItem,mouse.x,0).x;nameWidth=Math.max(100,Math.min(500,nameWidth+x-startX));startX=x}}}DarkButton{text:"Размер"+(mode==="tree"&&sortKey==="size"?(ascending?" ↑":" ↓"):"");enabled:mode==="tree"&&!busy;Layout.minimumWidth:sizeWidth;Layout.preferredWidth:sizeWidth;Layout.maximumWidth:sizeWidth;onClicked:if(mode==="tree"&&!busy){ascending=sortKey==="size"?!ascending:false;sortKey="size";offset=0;refresh()}}DarkButton{text:"Изменён"+(sortKey==="mtime"?(ascending?" ↑":" ↓"):"");visible:mode==="tree";Layout.minimumWidth:dateWidth;Layout.preferredWidth:dateWidth;Layout.maximumWidth:dateWidth;enabled:!busy;onClicked:{ascending=sortKey==="mtime"?!ascending:false;sortKey="mtime";offset=0;refresh()}}Label{text:"Путь / сведения";Layout.fillWidth:true}}
 ListView{id:list;maximumFlickVelocity:6500;flickDeceleration:2200;cacheBuffer:2200;boundsBehavior:Flickable.StopAtBounds;visible:mode!=="settings"&&mode!=="scan";Layout.fillWidth:true;Layout.fillHeight:true;clip:true;model:rows;reuseItems:true;onContentYChanged:{var ahead=Math.max(1800,Math.abs(verticalVelocity)*1.2);if(contentY+height>=contentHeight-ahead && contentHeight>height && verticalVelocity>=0)win.more();else if(contentY<ahead && verticalVelocity<0 && baseOffset>0)win.previous()}ScrollBar.vertical:ThemedBar{}
 WheelHandler{target:null;acceptedDevices:PointerDevice.Mouse;onWheel:function(event){win.wheelScroll(list,event.angleDelta.y);event.accepted=true}}
 delegate:Rectangle{required property var modelData;required property int index;width:list.width;height:38;radius:4;color:selectedPaths[modelData.path]===true?"#285b91":index%2?win.alternate:win.surface;RowLayout{anchors.fill:parent;anchors.leftMargin:7;anchors.rightMargin:19;anchors.topMargin:7;anchors.bottomMargin:7;spacing:columnGap;Label{text:(modelData.kind===1?"📁 ":modelData.kind===0?"📄 ":"")+modelData.name;elide:Text.ElideMiddle;clip:true;Layout.minimumWidth:effectiveNameWidth;Layout.preferredWidth:effectiveNameWidth;Layout.maximumWidth:effectiveNameWidth}Item{Layout.minimumWidth:5;Layout.preferredWidth:5;Layout.maximumWidth:5}Label{text:bytes(modelData.bytes);elide:Text.ElideRight;clip:true;Layout.minimumWidth:sizeWidth;Layout.preferredWidth:sizeWidth;Layout.maximumWidth:sizeWidth}Label{visible:mode==="tree";text:modelData.mtime?new Date(Number(modelData.mtime)*1000).toLocaleDateString(Qt.locale(),"dd.MM.yyyy"):"—";elide:Text.ElideRight;clip:true;Layout.minimumWidth:dateWidth;Layout.preferredWidth:dateWidth;Layout.maximumWidth:dateWidth}Label{text:modelData.path!==undefined?modelData.path:"Файлы: "+modelData.files+" / папки: "+modelData.dirs;elide:Text.ElideMiddle;clip:true;Layout.minimumWidth:0;Layout.fillWidth:true}}MouseArea{anchors.fill:parent;hoverEnabled:true;acceptedButtons:Qt.LeftButton|Qt.RightButton;onClicked:function(mouse){selectRow(modelData.path||"",(mouse.modifiers & Qt.ControlModifier)!==0);if(mouse.button===Qt.RightButton){menuRow=modelData;rowMenu.popup()}}onDoubleClicked:if(mode==="tree"&&scoped)locate(modelData);else if(mode==="tree")enter(modelData);else if(mode==="advanced")locate(modelData)}}
 } // ListView

 RowLayout{visible:pagedMode||mode==="verified_duplicates";DarkButton{text:"Копировать выбранные ("+Object.keys(selectedPaths).length+")";enabled:Object.keys(selectedPaths).length>0;onClicked:{clipboard.text=Object.keys(selectedPaths).join("\n");clipboard.selectAll();clipboard.copy()}}DarkButton{text:"Снять выбор";onClicked:clearSelection()}DarkButton{text:"Экспорт загруженных";enabled:!busy&&rows.length>0;onClicked:exportDialog.open()}DarkButton{text:"Загрузить предыдущие";enabled:pagedMode&&!busy&&baseOffset>0;onClicked:previous()}Label{text:"В памяти: "+rows.length+" • с позиции "+baseOffset}DarkButton{text:"Загрузить ещё";enabled:pagedMode&&!busy&&moreRows;onClicked:more()}}
 ScrollView{visible:mode==="scan"||mode==="settings";Layout.fillWidth:true;Layout.fillHeight:true;ThemedArea{text:logText;readOnly:true;wrapMode:Text.Wrap}}
 }}
 RowLayout{Layout.fillWidth:true;BusyIndicator{running:busy;visible:busy;Layout.preferredWidth:30;Layout.preferredHeight:30}Label{text:"Запрос: "+Math.round(lastLatency)+" мс"}Label{id:status;text:"Готово";Layout.fillWidth:true;elide:Text.ElideRight}}
 }
}
