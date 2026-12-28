// Port of Omarchy's image picker (shell/plugins/image-picker/ImagePicker.qml)
// to plain QtQuick, with the FunStorm colours.
// It stays in memory (funstorm-picker.service) and opens on the KWin shortcut "Wallpaper Picker".
// Pictures come from the ready-made copies of funstorm-wallpaper-cache.
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import QtQuick.Shapes
import QtCore
import org.kde.layershell as LayerShell
import org.kde.plasma.plasma5support as P5Support
import org.kde.plasma.workspace.dbus as DBus

Window {
    id: root
    visible: false
    width: Screen.width; height: Screen.height
    color: "transparent"
    title: "Wallpaper Picker"
    // An overlay surface: no window animation, no tiling, and the keyboard is ours at once.
    LayerShell.Window.scope: "funstorm-picker"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    readonly property string home: String(StandardPaths.writableLocation(StandardPaths.HomeLocation)).replace("file://", "")
    readonly property string copies: "file://" + home + "/.local/share/funstorm-wallpapers/"
    property var files: []
    property string listText: ""

    function read(url) {
        const x = new XMLHttpRequest()
        try { x.open("GET", url, false); x.send() } catch (e) { return "" }
        return x.responseText || ""
    }
    // Take the list again if it has changed; stay on the picture that is selected.
    function refresh() {
        const t = read(copies + "list.json")
        if (!t || t === listText) return
        const at = files.length ? files[selectedIndex].path : ""
        listText = t
        files = JSON.parse(t)
        selectPath(at)
    }
    function selectPath(path) {
        const i = files.findIndex(f => f.path === path)
        selectedIndex = i < 0 ? 0 : i
    }
    function open() {
        if (visible) { cancel(); return }
        refresh()
        animate = false
        selectPath(read("file://" + home + "/.local/state/funstorm-wallpaper-current").trim())
        visible = true
        requestActivate()
        carousel.forceActiveFocus()
        Qt.callLater(() => root.animate = true)
        run(home + "/.local/bin/funstorm-wallpaper-cache")     // new pictures join in when ready
    }
    function run(command) { exec.connectSource(command) }
    P5Support.DataSource {
        id: exec
        engine: "executable"
        onNewData: function (source, data) {
            disconnectSource(source)
            if (String(data.stdout).indexOf("changed") >= 0) root.refresh()
        }
    }
    DBus.SignalWatcher {
        busType: DBus.BusType.Session
        service: "org.kde.kglobalaccel"
        path: "/component/kwin"
        iface: "org.kde.kglobalaccel.Component"
        function dbusglobalShortcutPressed(component, shortcut, time) {
            if (String(shortcut) === "Wallpaper Picker") root.open()
        }
    }
    Component.onCompleted: refresh()

    // FunStorm (Omarchy theme) colours
    property color scrim: Qt.rgba(0, 0, 0, 0.5)
    property color selectedBorder: "#8d8d8d"
    property color unselectedBorder: Qt.rgba(1, 1, 1, 0.28)

    // Omarchy sizes
    property int expandedWidth: 768
    property int expandedHeight: 475
    property int sliceWidth: 108
    property int sliceHeight: 432
    property int sliceSpacing: -30
    property int skewOffset: 28

    property int selectedIndex: 0
    property bool animate: false

    function pick(path) {
        run(home + "/.local/bin/funstorm-wallpaper-set '" + path.replace(/'/g, "'\\''") + "'")
        visible = false
    }
    function cancel() { visible = false }
    function selectAdjacent(d) {
        const n = files.length; if (n === 0) return
        selectedIndex = (selectedIndex + d + n) % n
    }
    function applySelected() { if (files.length > 0) pick(files[selectedIndex].path) }

    Rectangle { anchors.fill: parent; color: root.scrim }
    MouseArea { anchors.fill: parent; onClicked: root.cancel() }
    // Wheel and two fingers turn the row.
    WheelHandler {
        property real left: 0
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        orientation: Qt.Vertical | Qt.Horizontal
        onWheel: event => {
            const d = Math.abs(event.angleDelta.x) > Math.abs(event.angleDelta.y) ? event.angleDelta.x : event.angleDelta.y
            if (left * d < 0) left = 0
            left += d
            while (Math.abs(left) >= 60) { root.selectAdjacent(left > 0 ? -1 : 1); left -= Math.sign(left) * (Math.abs(d) >= 120 ? 120 : 60); if (Math.abs(d) >= 120) { left = 0 } }
        }
    }

    Item {
        id: card
        visible: root.files.length > 0
        width: Math.min(parent.width - 80, root.expandedWidth + 13 * (root.sliceWidth + root.sliceSpacing) + 40)
        height: root.expandedHeight + 60
        anchors.centerIn: parent
        MouseArea { anchors.fill: parent; onClicked: {} }

        Item {
            id: carousel
            anchors.top: parent.top
            anchors.topMargin: 30
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 30
            anchors.horizontalCenter: parent.horizontalCenter
            width: root.expandedWidth + 13 * (root.sliceWidth + root.sliceSpacing)
            focus: true

            readonly property real itemStep: root.sliceWidth + root.sliceSpacing
            readonly property real previewX: (width - root.expandedWidth) / 2

            Keys.onPressed: function(event) {
                if (event.key === Qt.Key_Escape) { root.cancel(); event.accepted = true }
                else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) { root.applySelected(); event.accepted = true }
                else if (event.key === Qt.Key_Left || event.key === Qt.Key_Backtab
                         || (event.key === Qt.Key_Tab && (event.modifiers & Qt.ShiftModifier))) { root.selectAdjacent(-1); event.accepted = true }
                else if (event.key === Qt.Key_Right || event.key === Qt.Key_Tab) { root.selectAdjacent(1); event.accepted = true }
            }
            Component.onCompleted: forceActiveFocus()

            Repeater {
                model: root.files
                delegate: Item {
                    id: item
                    required property int index
                    required property var modelData

                    // shortest signed distance around the ring (wrap-around carousel)
                    readonly property int relativeIndex: {
                        const n = root.files.length
                        let r = index - root.selectedIndex
                        if (r > n / 2) r -= n
                        if (r < -n / 2) r += n
                        return r
                    }
                    readonly property bool selected: index === root.selectedIndex
                    readonly property bool nearby: Math.abs(relativeIndex) <= 16

                    visible: nearby
                    x: selected ? carousel.previewX
                       : (relativeIndex < 0 ? carousel.previewX + relativeIndex * carousel.itemStep
                                            : carousel.previewX + root.expandedWidth + root.sliceSpacing + (relativeIndex - 1) * carousel.itemStep)
                    width: selected ? root.expandedWidth : root.sliceWidth
                    height: selected ? root.expandedHeight : root.sliceHeight
                    y: selected ? 0 : (root.expandedHeight - root.sliceHeight) / 2
                    z: selected ? 100 : 50 - Math.min(Math.abs(relativeIndex), 40)

                    // Only near the middle: an item that jumps round the ring must not fly across.
                    readonly property bool smooth_: root.animate && Math.abs(relativeIndex) <= 12
                    Behavior on x { enabled: item.smooth_; NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }
                    Behavior on width { enabled: item.smooth_; NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }
                    Behavior on height { enabled: item.smooth_; NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }
                    Behavior on y { enabled: item.smooth_; NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }

                    readonly property real skAbs: Math.abs(root.skewOffset)
                    readonly property real topLeft: root.skewOffset >= 0 ? skAbs : 0
                    readonly property real topRight: root.skewOffset >= 0 ? width : width - skAbs
                    readonly property real bottomRight: root.skewOffset >= 0 ? width - skAbs : width
                    readonly property real bottomLeft: root.skewOffset >= 0 ? 0 : skAbs

                    Item {
                        id: maskShape
                        anchors.fill: parent
                        visible: false
                        layer.enabled: true
                        Shape {
                            anchors.fill: parent
                            antialiasing: true
                            preferredRendererType: Shape.CurveRenderer
                            ShapePath {
                                fillColor: "white"; strokeColor: "transparent"
                                startX: item.topLeft; startY: 0
                                PathLine { x: item.topRight; y: 0 }
                                PathLine { x: item.bottomRight; y: item.height }
                                PathLine { x: item.bottomLeft; y: item.height }
                                PathLine { x: item.topLeft; y: 0 }
                            }
                        }
                    }

                    Item {
                        anchors.fill: parent
                        layer.enabled: true
                        layer.smooth: true
                        layer.effect: MultiEffect {
                            maskEnabled: true
                            maskSource: maskShape
                            maskThresholdMin: 0.3
                            maskSpreadAtMin: 0.3
                        }
                        // The narrow copy for the row, the wide one for the middle and its neighbours.
                        Image {
                            anchors.fill: parent
                            visible: wide.status !== Image.Ready
                            source: item.nearby ? root.copies + "slice/" + item.modelData.id + ".jpg" : ""
                            fillMode: Image.PreserveAspectCrop
                            asynchronous: true
                            smooth: true
                        }
                        Image {
                            id: wide
                            anchors.fill: parent
                            source: Math.abs(item.relativeIndex) <= 3 ? root.copies + "wide/" + item.modelData.id + ".jpg" : ""
                            fillMode: Image.PreserveAspectCrop
                            asynchronous: true
                            smooth: true
                        }
                        Rectangle {
                            anchors.fill: parent
                            color: Qt.rgba(0, 0, 0, item.selected ? 0 : 0.42)
                        }
                    }

                    Shape {
                        anchors.fill: parent
                        antialiasing: true
                        preferredRendererType: Shape.CurveRenderer
                        ShapePath {
                            fillColor: "transparent"
                            strokeColor: item.selected ? root.selectedBorder : root.unselectedBorder
                            strokeWidth: item.selected ? 3 : 1
                            startX: item.topLeft; startY: 0
                            PathLine { x: item.topRight; y: 0 }
                            PathLine { x: item.bottomRight; y: item.height }
                            PathLine { x: item.bottomLeft; y: item.height }
                            PathLine { x: item.topLeft; y: 0 }
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: item.selected ? root.applySelected() : (root.selectedIndex = item.index)
                    }
                }
            }
        }
    }
}
