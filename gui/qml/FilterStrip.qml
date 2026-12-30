
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

ColumnLayout {
    id: f
    required property var app
    spacing:9
    RowLayout {
        Layout.fillWidth:true
        spacing:9
        Choice {
            objectName:"filter-kind"
            model:["Все объекты","Файлы","Папки","Ссылки"]
            label:"Тип объекта"
            currentIndex:f.app.kind+1
            onActivated:{f.app.kind=currentIndex-1;f.app.findNow()}
        }
        Field {
            objectName:"filter-extension"
            Layout.fillWidth:true
            Layout.minimumWidth:60
            text:f.app.ext
            placeholderText:"Расширение"
            onTextEdited:{f.app.ext=text;f.app.changedQuery()}
            onAccepted:f.app.findNow()
        }
        Field {
            objectName:"filter-min"
            Layout.preferredWidth:f.app.tight ? 93 : 113
            Layout.minimumWidth:65
            placeholderText:"От, МБ"
            text:f.app.minMB
            validator:RegularExpressionValidator{regularExpression:/[0-9]*([.,][0-9]*)?/}
            onTextEdited:{f.app.minMB=text;f.app.changedQuery()}
            onAccepted:f.app.findNow()
        }
        Field {
            objectName:"filter-max"
            Layout.preferredWidth:f.app.tight ? 93 : 113
            Layout.minimumWidth:65
            placeholderText:"До, МБ"
            text:f.app.maxMB
            validator:RegularExpressionValidator{regularExpression:/[0-9]*([.,][0-9]*)?/}
            onTextEdited:{f.app.maxMB=text;f.app.changedQuery()}
            onAccepted:f.app.findNow()
        }
        FlatButton {
            objectName:"reset-filters"
            text:"Сбросить"
            enabled:f.app.filtered
            onClicked:{f.app.clearFilters();f.app.findNow()}
        }
    }
    RowLayout {
        Layout.fillWidth:true
        spacing:9
        Choice {
            label:"Сопоставление имени"
            model:["По имени","Точно","Начинается с","По маске"]
            property var modes:["","exact","prefix","glob"]
            currentIndex: Math.max(0,modes.indexOf(f.app.matchType))
            onActivated:{f.app.matchType=modes[currentIndex];f.app.findNow()}
        }
        Field {
            objectName:"filter-path"
            visible:f.app.mode!=="tree"
            Layout.fillWidth:true
            Layout.minimumWidth:100
            placeholderText:"Папка или часть полного пути"
            text:f.app.within
            onTextEdited:{f.app.within=text;f.app.changedQuery()}
            onAccepted:f.app.findNow()
        }
        Toggle {
            visible:f.app.mode==="tree"
            text:"Папки сверху"
            checked:f.app.preferences.foldersFirst
            onToggled:{f.app.preferences.foldersFirst=checked;f.app.findNow()}
        }
        Item {visible:f.app.mode==="tree"; Layout.fillWidth:true}
        FlatButton {text:"Применить";primary:true;onClicked:f.app.findNow()}
    }
}
