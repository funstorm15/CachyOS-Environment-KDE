// Port of Omarchy's background plugin transition (shell/plugins/background/Background.qml):
// the new image is revealed from the centre by a slanted band.
// Two frames take turns, so a picture is read once. It comes from the ready-made copy in screen size
// (funstorm-wallpaper-cache); the original is only used when there is no copy yet.
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import QtQuick.Shapes
import QtCore
import org.kde.plasma.plasmoid

WallpaperItem {
    id: root

    readonly property string configured: plain(root.configuration.Image || "")
    property Item front: a          // what is shown
    readonly property Item back: front === a ? b : a
    property bool revealing: false
    property real revealProgress: 1
    readonly property size physicalSize: Qt.size(Math.round(width * Screen.devicePixelRatio), Math.round(height * Screen.devicePixelRatio))
    readonly property string copies: StandardPaths.writableLocation(StandardPaths.GenericDataLocation) + "/funstorm-wallpapers/screen/"

    function plain(p) { return String(p).replace(/^file:\/\//, "") }

    onConfiguredChanged: show()
    Component.onCompleted: show()

    function show() {
        if (!configured) return
        if (revealing) settle()
        if (front.path === configured) { back.path = ""; return }
        if (!front.path) { front.path = configured; return }
        if (back.path === configured && back.ready) start()
        else back.path = configured            // starts when it has loaded
    }
    function start() { revealProgress = 0; revealing = true; reveal.restart() }
    function settle() {
        reveal.stop()
        front = back
        revealing = false
        revealProgress = 1
        back.path = ""                         // frees the old picture
    }

    NumberAnimation {
        id: reveal
        target: root; property: "revealProgress"
        from: 0; to: 1; duration: 380
        easing.type: Easing.OutCubic           // moves at once, lands softly
        onFinished: root.settle()
    }

    Rectangle { anchors.fill: parent; color: "black" }

    component Frame: Item {
        id: frame
        property string path: ""
        property bool original: false
        readonly property bool ready: path !== "" && image.status === Image.Ready
        readonly property bool isBack: root.back === frame
        anchors.fill: parent
        z: isBack ? 1 : 0
        visible: !isBack || (root.revealing && ready)
        onPathChanged: original = false
        layer.enabled: isBack && root.revealing
        layer.smooth: true
        layer.effect: MultiEffect {
            maskEnabled: true
            maskSource: revealMask
            maskThresholdMin: 0.5
            maskSpreadAtMin: 0.02
        }
        Image {
            id: image
            anchors.fill: parent
            source: !frame.path || root.width < 1 ? ""
                  : frame.original ? "file://" + encodeURI(frame.path).replace(/#/g, "%23").replace(/\?/g, "%3F")
                  : root.copies + Qt.md5(encodeURIComponent(frame.path)) + ".jpg"
            sourceSize: frame.original ? root.physicalSize : undefined
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            cache: false
            smooth: true
            onStatusChanged: {
                if (status === Image.Error && frame.path && !frame.original) Qt.callLater(function () { frame.original = true })
                else if (status === Image.Ready && frame.isBack && frame.path === root.configured && !root.revealing) root.start()
            }
        }
    }
    Frame { id: a }
    Frame { id: b }

    Item {
        id: revealMask
        anchors.fill: parent
        visible: false
        layer.enabled: root.revealing
        readonly property real slant: -0.18
        readonly property real centerTop: width / 2 - slant * height / 2
        readonly property real centerBottom: width / 2 + slant * height / 2
        readonly property real reach: width / 2 + Math.abs(slant) * height / 2 + 4
        readonly property real spread: reach * root.revealProgress
        Shape {
            anchors.fill: parent
            antialiasing: true
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                fillColor: "white"; strokeColor: "transparent"
                startX: revealMask.centerTop - revealMask.spread; startY: 0
                PathLine { x: revealMask.centerTop + revealMask.spread; y: 0 }
                PathLine { x: revealMask.centerBottom + revealMask.spread; y: revealMask.height }
                PathLine { x: revealMask.centerBottom - revealMask.spread; y: revealMask.height }
                PathLine { x: revealMask.centerTop - revealMask.spread; y: 0 }
            }
        }
    }
}
