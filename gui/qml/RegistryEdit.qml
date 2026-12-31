import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

Dialog {
    id: dialog
    required property var desk
    readonly property var app: desk.app
    readonly property var kinds: [1,2,4,11,7,3]
    readonly property var hints: ["Строковое значение","Строка с переменными окружения","Число от 0 до 4 294 967 295 или 0x…","Беззнаковое целое до 64 бит или 0x…","По одной строке на элемент","Байты в формате 01 2A FF"]
    readonly property bool compact: app.height<610
    property var original: null
    property string issue: ""
    function begin(row) {
        original=row;issue=""
        valueName.text=row?row.name:""
        type.currentIndex=row?kinds.indexOf(row.kind):0
        contents.text=row?row.text:""
        contents.cursorPosition=0
        open()
    }
    function review() {
        if(desk.loading)return
        issue=""
        var args={action:original?"edit":"create",path:desk.path,name:valueName.text,kind:kinds[type.currentIndex],value:contents.text}
        if(original)args.stamp=original.stamp
        desk.preview(args)
    }
    parent:Overlay.overlay
    anchors.centerIn:parent
    modal:true
    focus:true
    width:Math.min(580,app.width-42)
    padding:compact?15:22
    closePolicy:desk.loading?Popup.NoAutoClose:Popup.CloseOnEscape
    onOpened:Qt.callLater(function(){
        if(dialog.original){contents.forceActiveFocus();contents.selectAll()}else valueName.forceActiveFocus()
    })
    onClosed:{contents.text="";valueName.text="";original=null;issue="";desk.proposal=({});desk.review=({})}
    background:Rectangle{color:dialog.app.raised;radius:12;border.color:dialog.app.dividerStrong}
    header:UiText {text:dialog.original?"Изменить параметр":"Новый параметр";leftPadding:dialog.padding;topPadding:dialog.padding;font.pixelSize:21;font.weight:Font.DemiBold}
    contentItem:ColumnLayout {
        spacing:dialog.compact?7:12
        UiText {Layout.fillWidth:true;Layout.minimumWidth:0;elide:Text.ElideMiddle;text:dialog.desk.path;color:dialog.app.muted;font.pixelSize:13}
        RowLayout {
            Layout.fillWidth:true;spacing:10
            Field {id:valueName;objectName:"reg-name";Layout.fillWidth:true;Layout.minimumWidth:0;placeholderText:"Пустое имя — (По умолчанию)";enabled:!dialog.original;maximumLength:16383;Accessible.name:"Имя параметра"}
            Choice {id:type;objectName:"reg-type";Layout.preferredWidth:171;model:["REG_SZ","REG_EXPAND_SZ","REG_DWORD","REG_QWORD","REG_MULTI_SZ","REG_BINARY"];label:"Тип значения"}
        }
        UiText {text:dialog.hints[type.currentIndex]||"";color:dialog.app.muted;Layout.fillWidth:true;font.pixelSize:13}
        Rectangle {
            Layout.fillWidth:true;implicitHeight:dialog.compact?99:165
            color:dialog.app.field;radius:7;border.color:contents.activeFocus?dialog.app.accent:dialog.app.dividerStrong;border.width:contents.activeFocus?2:1
            Flickable {
                id:scroll;anchors.fill:parent;anchors.margins:7;clip:true;boundsBehavior:Flickable.StopAtBounds
                contentWidth:width;contentHeight:Math.max(height,contents.implicitHeight)
                ScrollBar.vertical:Rail{}
                TextEdit {
                    id:contents;objectName:"reg-data";width:scroll.width-12;height:Math.max(scroll.height,implicitHeight)
                    textFormat:TextEdit.PlainText;wrapMode:TextEdit.WrapAnywhere;selectByMouse:true;activeFocusOnTab:true
                    color:dialog.app.ink;selectionColor:dialog.app.selectText;selectedTextColor:"white";font.family:"Consolas";font.pixelSize:14
                    Accessible.name:"Данные параметра"
                    onCursorRectangleChanged:{
                        if(cursorRectangle.y<scroll.contentY)scroll.contentY=cursorRectangle.y
                        else if(cursorRectangle.y+cursorRectangle.height>scroll.contentY+scroll.height)scroll.contentY=cursorRectangle.y+cursorRectangle.height-scroll.height
                    }
                    Keys.onPressed:function(e){if(e.modifiers===Qt.ControlModifier && e.key===Qt.Key_Return){dialog.review();e.accepted=true}}
                }
            }
        }
        UiText {Layout.fillWidth:true;Layout.minimumWidth:0;visible:!!dialog.issue;text:dialog.issue;color:dialog.app.warn;wrapMode:Text.WrapAnywhere;maximumLineCount:2}
        RowLayout {
            Layout.fillWidth:true;spacing:10
            UiText {Layout.fillWidth:true;text:"Запись только после проверки";color:dialog.app.muted;font.pixelSize:12}
            FlatButton {objectName:"reg-cancel";text:"Отмена";enabled:!dialog.desk.loading;onClicked:dialog.close()}
            FlatButton {objectName:"reg-preview";text:"Проверить";glyph:"shield";primary:true;enabled:!dialog.desk.loading;onClicked:dialog.review()}
        }
    }
}
