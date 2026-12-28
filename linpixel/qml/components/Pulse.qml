import QtQuick
import Linpixel
import ".."

// A slow "breathing" opacity for small status dots, in a few steps a second.
// A NumberAnimation here redraws the whole notch window, and with it KWin's glass, on every
// screen refresh (165 times a second) for as long as an agent works. Eight steps look the same.
Timer {
    id: root
    property bool active: false
    property real low: 0.3
    property int period: 1600
    property real value: 1
    property real phase: 0
    interval: 125
    repeat: true
    running: active && Theme.motion
    onTriggered: {
        phase = (phase + interval / period) % 1
        value = low + (1 - low) * (0.5 + 0.5 * Math.cos(phase * 2 * Math.PI))
    }
    onRunningChanged: if (!running) { phase = 0; value = 1 }
}
