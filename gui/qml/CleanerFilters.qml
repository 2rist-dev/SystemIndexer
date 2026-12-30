import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
RowLayout {
    id: bar
    required property var desk
    property var app: desk.app
    spacing: 9
    Choice {
        Layout.fillWidth: true; Layout.minimumWidth: 120; Layout.preferredWidth: 190
        label:"Диск или папка"; objectName:"cleaner-volume"
        model:bar.desk.driveList
        currentIndex:Math.min(bar.desk.volumeIndex,count-1)
        contentItem: UiText {text:parent.displayText; elide:Text.ElideMiddle}
        onActivated:function(i){bar.desk.volumeIndex=i;bar.desk.filterChanged()}
    }
    Choice {
        label:"Возраст файлов"; objectName:"cleaner-days"
        Layout.preferredWidth:184;Layout.minimumWidth:147
        model:["Любой возраст","Старше 7 дней","Старше 30 дней","Старше 90 дней","Старше года"]
        currentIndex:[0,7,30,90,365].indexOf(bar.desk.days)
        onActivated:function(i){bar.desk.days=[0,7,30,90,365][i];bar.desk.filterChanged()}
    }
    Choice {
        label:"Минимальный размер"; objectName:"cleaner-size"
        Layout.preferredWidth:155;Layout.minimumWidth:121
        model:["Все размеры","От 1 МБ","От 10 МБ","От 100 МБ","От 1 ГБ"]
        currentIndex:[0,1,10,100,1024].indexOf(bar.desk.minMB)
        onActivated:function(i){bar.desk.minMB=[0,1,10,100,1024][i];bar.desk.filterChanged()}
    }
    FlatButton {
        glyph:"restore";hint:"Сбросить фильтры";subtle:true
        visible:bar.desk.days!==30||bar.desk.minMB!==0||bar.desk.volumeIndex!==0
        onClicked:{bar.desk.days=30;bar.desk.minMB=0;bar.desk.volumeIndex=0;bar.desk.filterChanged()}
    }
}
