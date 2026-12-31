
import QtQuick
import QtQuick.Shapes

Item {
    id: root
    implicitWidth: 20
    implicitHeight: 20
    property string name: ""
    property color ink
    property real weight: 1.75
    Accessible.ignored: true
    function outline(icon) {
        switch (icon) {
        case "star": return "M12 2 L15 8.6 L22 9.4 L16.8 14.2 L18.2 21.5 L12 17.8 L5.8 21.5 L7.2 14.2 L2 9.4 L9 8.6 Z"
        case "registry": return "M3 3 H10 V10 H3 Z M14 3 H21 V10 H14 Z M14 14 H21 V21 H14 Z M3 14 H10 V21 H3 Z M6.5 10 V14 M10 17.5 H14"
        case "sidebar": return "M3 4 H21 V20 H3 Z M10 4 V20 M5.5 8 H7.5 M5.5 12 H7.5"
        case "text": return "M4 6 V3 H20 V6 M12 3 V20 M8 20 H16"
        case "clean": return "M12 12 L20 3 Q21 2 22 3 Q23 4 22 5 L14 14 M12 10 Q8 9 6 13 Q4 17 2 18 Q7 22 15 21 L18 16 Z M8 20 L11 17 M12 21 L14 19 M4 3 V9 M1 6 H7 M10 2 V5 M8.5 3.5 H11.5"
        case "shield": return "M12 2 L21 6 V11 Q21 18 12 22 Q3 18 3 11 V6 Z M8 12 L11 15 L16 9"
        case "trash": return "M3 6 H21 M9 6 V3 H15 V6 M5 6 L6 20 Q6 21 8 21 H16 Q18 21 18 20 L19 6 M10 10 V17 M14 10 V17"
        case "restore": return "M4 11 A8 8 0 1 1 5 17 M4 5 V11 H10 M12 8 V13 L15 15"
        case "block": return "M22 12 A10 10 0 1 1 2 12 A10 10 0 1 1 22 12 M5 5 L19 19"
        case "chip": return "M5 5 H19 V19 H5 Z M8 2 V5 M12 2 V5 M16 2 V5 M8 19 V22 M12 19 V22 M16 19 V22 M2 8 H5 M2 12 H5 M2 16 H5 M19 8 H22 M19 12 H22 M19 16 H22 M9 9 H15 V15 H9 Z"
        case "globe": return "M22 12 A10 10 0 1 1 2 12 A10 10 0 1 1 22 12 M2 12 H22 M12 2 C6 8 6 16 12 22 C18 16 18 8 12 2"
        case "find": return "M18 10.5 A7.5 7.5 0 1 1 3 10.5 A7.5 7.5 0 1 1 18 10.5 M16 16 L21 21"
        case "folder": return "M2.5 7 V5 Q2.5 3.5 4 3.5 H9 L12 6.5 H20 Q21.5 6.5 21.5 8 V18.5 Q21.5 20.5 19.5 20.5 H4.5 Q2.5 20.5 2.5 18.5 Z M3 10 H21"
        case "drive": return "M2 15 L5.5 5 Q6 4 7 4 H17 Q18 4 18.5 5 L22 15 M4 13.5 H20 Q22 13.5 22 15.5 V18 Q22 20 20 20 H4 Q2 20 2 18 V15.5 Q2 13.5 4 13.5 Z M16 16.8 H16.1 M19 16.8 H19.1"
        case "history": return "M3.6 9 A9 9 0 1 1 3.5 15 M3 4.5 V9.5 H8 M12 7 V12 L15.6 14.5"
        case "sizes": return "M4 4 V20 H21 M8 6 H19 V8 H8 Z M8 11 H16 V13 H8 Z M8 16 H12"
        case "copy": return "M9 7 H19 Q21 7 21 9 V19 Q21 21 19 21 H9 Q7 21 7 19 V9 Q7 7 9 7 Z M16 4 V3.8 Q16 2.5 14 2.5 H5 Q2.5 2.5 2.5 5 V14 Q2.5 16 4 16"
        case "cut": return "M5 5 L19 19 M19 5 L12 12 M5 19 L9 15 M6.5 7 A2.5 2.5 0 1 1 6.5 2 A2.5 2.5 0 1 1 6.5 7 M17.5 22 A2.5 2.5 0 1 1 17.5 17 A2.5 2.5 0 1 1 17.5 22"
        case "paste": return "M8 4 H16 Q18 4 18 6 V20 Q18 22 16 22 H5 Q3 22 3 20 V7 Q3 5 5 5 H8 M8 4 V2 H14 V4 M8 10 H14 M8 14 H14 M8 18 H12"
        case "folder-add": return "M2.5 7 V5 Q2.5 3.5 4 3.5 H9 L12 6.5 H20 Q21.5 6.5 21.5 8 V18.5 Q21.5 20.5 19.5 20.5 H4.5 Q2.5 20.5 2.5 18.5 Z M12 10 V17 M8.5 13.5 H15.5"
        case "edit": return "M4 17.5 V21 H7.5 L19.8 8.7 L16.3 5.2 Z M14.8 6.7 L18.3 10.2 M3 3 H10"
        case "empty": return "M2 9 V5 Q2 3 4 3 H9 L12 6 H20 Q22 6 22 8 V18 Q22 20 20 20 H4 Q2 20 2 18 Z M9 13 H15"
        case "apps": return "M3 3 H10 V10 H3 Z M14 3 H21 V10 H14 Z M3 14 H10 V21 H3 Z M14 14 H21 V21 H14 Z"
        case "scan": return "M3 8 V5 Q3 3 5 3 H8 M16 3 H19 Q21 3 21 5 V8 M3 16 V19 Q3 21 5 21 H8 M16 21 H19 Q21 21 21 19 V16 M3 12 H21 M8 8 H16 M8 16 H16"
        case "pulse": return "M2 12 H7 L10 4 L14 20 L17 12 H22"
        case "settings": return "M9.5 2.5 H14.5 L15.2 5.2 L17.3 6.4 L20 5.7 L22.2 9.6 L20.2 11.5 V13 L22.2 15 L19.9 18.9 L17 18.1 L15 19.3 L14.4 21.8 H9.6 L9 19.3 L7 18.1 L4.1 18.9 L1.8 15 L3.8 13 V11.5 L1.8 9.6 L4 5.7 L6.7 6.4 L8.8 5.2 Z M15.5 12 A3.5 3.5 0 1 1 8.5 12 A3.5 3.5 0 1 1 15.5 12"
        case "refresh": return "M20.5 10 A8.8 8.8 0 0 0 5 6.4 L3.5 8 M3.5 3.5 V8.5 H8.5 M3.5 14 A8.8 8.8 0 0 0 19 17.6 L20.5 16 M20.5 20.5 V15.5 H15.5"
        case "filters": return "M3 6.5 H7 M11 6.5 H21 M3 17.5 H13 M17 17.5 H21 M11 6.5 A2 2 0 1 1 7 6.5 A2 2 0 1 1 11 6.5 M17 17.5 A2 2 0 1 1 13 17.5 A2 2 0 1 1 17 17.5"
        case "up": return "M5 11 L12 4 L19 11 M12 4 V20"
        case "down": return "M5 13 L12 20 L19 13 M12 20 V4"
        case "back": return "M10 5 L3 12 L10 19 M3 12 H21"
        case "forward": return "M14 5 L21 12 L14 19 M21 12 H3"
        case "right": return "M9 5 L16 12 L9 19"
        case "left": return "M15 5 L8 12 L15 19"
        case "chevron": return "M5 9 L12 16 L19 9"
        case "export": return "M5 15 H3.5 V19 Q3.5 21 5.5 21 H18.5 Q20.5 21 20.5 19 V15 H19 M12 3 V15 M7 10 L12 15 L17 10"
        case "map": return "M3 4 H21 V20 H3 Z M12 4 V20 M12 11 H21 M17 11 V20"
        case "close": return "M6 6 L18 18 M6 18 L18 6"
        case "check": return "M4 12 L9.5 17.5 L20 6.5"
        case "file": return "M5 3 Q5 2 6 2 H14 L20 8 V20 Q20 22 18 22 H6 Q4 22 4 20 V4 Q4 2 6 2 M14 2 V8 H20 M8 13 H16 M8 17 H13"
        case "code": return "M7.5 6 L2 12 L7.5 18 M16.5 6 L22 12 L16.5 18 M14 4 L10 20"
        case "image": return "M5 3 H19 Q21 3 21 5 V19 Q21 21 19 21 H5 Q3 21 3 19 V5 Q3 3 5 3 Z M3 17 L8 12 L12 16 L15 13 L21 19 M17 8 A2 2 0 1 1 13 8 A2 2 0 1 1 17 8"
        case "video": return "M5 5 H15 V19 H5 Q3 19 3 17 V7 Q3 5 5 5 Z M15 10 L21 6 V18 L15 14"
        case "archive": return "M3 4 H21 V9 H3 Z M5 9 V20 H19 V9 M10 13 H14"
        case "link": return "M9 8 L13 4 A5 5 0 0 1 20 11 L16 15 M15 16 L11 20 A5 5 0 0 1 4 13 L8 9 M8 16 L16 8"
        case "external": return "M13 3 H21 V11 M21 3 L11 13 M10 5 H5 Q3 5 3 7 V19 Q3 21 5 21 H17 Q19 21 19 19 V14"
        case "alert": return "M10 4 Q12 1 14 4 L22 18 Q23 21 20 21 H4 Q1 21 2 18 Z M12 9 V14 M12 17.5 V17.6"
        case "database": return "M3.5 6 A8.5 3.5 0 1 0 20.5 6 A8.5 3.5 0 1 0 3.5 6 M3.5 6 V18 A8.5 3.5 0 0 0 20.5 18 V6 M3.5 12 A8.5 3.5 0 0 0 20.5 12"
        case "more": return "M5 12 H5.1 M12 12 H12.1 M19 12 H19.1"
        case "sun": return "M16.5 12 A4.5 4.5 0 1 1 7.5 12 A4.5 4.5 0 1 1 16.5 12 M12 1.5 V4 M12 20 V22.5 M1.5 12 H4 M20 12 H22.5 M4.6 4.6 L6.5 6.5 M17.5 17.5 L19.4 19.4 M4.6 19.4 L6.5 17.5 M17.5 6.5 L19.4 4.6"
        case "moon": return "M20 15 A9 9 0 0 1 9 4 A9 9 0 1 0 20 15 Z"
        case "pause": return "M7 5 V19 M17 5 V19"
        case "play": return "M6 3 L20 12 L6 21 Z"
        case "plus": return "M4 12 H20 M12 4 V20"
        case "timer": return "M21 12 A9 9 0 1 1 3 12 A9 9 0 1 1 21 12 M12 6 V12 L16 14"
        case "home": return "M3 11 L12 3 L21 11 V21 H15 V14 H9 V21 H3 Z"
        case "eye": return "M2 12 Q12 -3 22 12 Q12 27 2 12 Z M15 12 A3 3 0 1 1 9 12 A3 3 0 1 1 15 12"
        default: return ""
        }
    }
    Shape {
        width: 24
        height: 24
        scale: Math.min(root.width, root.height) / 24
        anchors.centerIn: parent
        ShapePath {
            strokeWidth: root.name === "more" ? 3.7 : root.weight
            strokeColor: root.ink
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathSvg { path: root.outline(root.name) }
        }
    }
}
