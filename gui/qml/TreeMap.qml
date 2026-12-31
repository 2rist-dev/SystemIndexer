
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: chart
    required property var app
    spacing:7
    property real zoom:1
    readonly property var colors:app.dark?["#235e55","#315677","#5a5083","#42677a","#725036","#3a6161"]:["#2d715b","#3b6387","#665690","#446978","#8b5a38","#426b64"]
    function layout(items,w,h) {
        if (!items.length || w<=0 || h<=0) return []
        var total=items.reduce(function(a,r){return a+Math.max(0,Number(r.bytes)||0)},0)
        var floor=Math.min(850,w*h/items.length*0.44), rest=w*h-floor*items.length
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
        split(nodes,0,0,w,h)
        return out
    }
    RowLayout {
        spacing:10;Layout.fillWidth:true
        UiText {text:"До 200 крупнейших объектов · мелкие блоки увеличены";color:chart.app.muted;font.pixelSize:12;Layout.fillWidth:true}
        UiText {text:Math.round(chart.zoom*100)+" %";font.pixelSize:12;color:chart.app.muted}
        Slider {
            Layout.preferredWidth:104;Layout.preferredHeight:20
            from:1;to:4;value:chart.zoom;stepSize:0.25
            Accessible.name:"Масштаб карты"
            onMoved:chart.zoom=value
        }
    }
    Flickable {
        id:scroll
        clip:true
        Layout.fillWidth:true;Layout.fillHeight:true
        contentWidth:width
        contentHeight:Math.max(height*chart.zoom,Math.ceil(chart.app.mapRows.length*1250/Math.max(1,width)))
        maximumFlickVelocity:6500
        flickDeceleration:1800
        boundsBehavior:Flickable.StopAtBounds
        ScrollBar.vertical:Rail{}
        WheelHandler {
            target:null;acceptedDevices:PointerDevice.Mouse
            onWheel:function(event){
                if(scroll.contentHeight>scroll.height+1)chart.app.wheelScroll(scroll,event.angleDelta.y)
                else chart.app.resultsView.fileWheel(event.angleDelta.y)
                event.accepted=true
            }
        }
        Repeater {
            model:chart.visible ? chart.layout(chart.app.mapRows,scroll.width,scroll.contentHeight) : []
            delegate:Rectangle {
                required property var modelData
                id:tile
                property var row:modelData.r
                x:modelData.x+1;y:modelData.y+1;width:Math.max(0,modelData.w-2);height:Math.max(0,modelData.h-2)
                radius:4
                color:chart.colors[modelData.i%chart.colors.length]
                border.width:area.containsMouse||chart.app.selected[row.path]?2:0
                border.color:chart.app.selected[row.path]?chart.app.accent:"white"
                clip:true
                Accessible.role:Accessible.Button
                Accessible.name:row.name+" "+chart.app.bytes(row.bytes)
                Accessible.onPressAction:chart.app.activate(row)
                UiText {
                    anchors.fill:parent;anchors.margins:7
                    visible:tile.width>=44&&tile.height>=28
                    text:tile.row.name+(tile.height>50?"\n"+chart.app.bytes(tile.row.bytes):"")
                    wrapMode:Text.WrapAnywhere;verticalAlignment:Text.AlignTop
                    color:"#ffffff";font.pixelSize:12;font.weight:Font.Medium
                }
                ToolTip.visible:area.containsMouse
                ToolTip.delay:400
                ToolTip.text:row.path+"\n"+chart.app.bytes(row.bytes)
                MouseArea {
                    id:area;anchors.fill:parent;hoverEnabled:true
                    cursorShape:Qt.PointingHandCursor
                    acceptedButtons:Qt.LeftButton|Qt.RightButton
                    onClicked:function(mouse){
                        if(mouse.button===Qt.RightButton)chart.app.showMenu(tile.row)
                        else if(tile.row.kind===1)chart.app.navigate(tile.row.id)
                        else chart.app.pick(tile.row,false)
                    }
                }
            }
        }
        UiText {
            anchors.centerIn:parent
            visible:chart.app.mapRows.length===0 && !chart.app.mapBusy
            text:chart.app.mapBusy?"Построение карты…":"В этой папке нет объектов"
            color:chart.app.muted
        }
    }
}
