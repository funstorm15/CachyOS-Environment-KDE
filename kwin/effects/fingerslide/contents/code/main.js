"use strict";
// Pick a desktop with three fingers. While the fingers move nothing on the screen changes except the
// drop in the panel (plasmoid funstorm.workspaces, which counts the same steps); when they leave,
// KWin goes straight to the desktop the drop stands on. InputActions calls "Finger Right" / "Finger
// Left" for every TICK units of a swipe and "Finger End" at its end (~/.config/inputactions).
// TICK and PER_DESKTOP are also in funstorm.workspaces and cubeswitch: change them together.
// While the cube is open it turns without ends and does the switching itself.
var TICK = 5;
var PER_DESKTOP = 90;    // finger travel for one desktop: smaller = faster

var held = false, raw = 0;

function desktopIndex(d) {
    var all = effects.desktops;
    for (var i = 0; i < all.length; ++i) if (all[i] === d) return i;
    return 0;
}
// Scripts can not ask which effect is on. A full-screen one is either the cube or the short zoom
// after a switch, and the zoom only lives for a moment after the desktop has changed.
var changed = 0, cube = false;
effects.desktopChanged.connect(function () { changed = Date.now(); });
function cubeOpen() { return effects.hasActiveFullScreenEffect && Date.now() - changed > 450; }
function tick(dir) {
    if (cube || cubeOpen()) { cube = true; held = false; return; }
    if (!held) { raw = desktopIndex(effects.currentDesktop); held = true; }
    raw = Math.max(0, Math.min(effects.desktops.length - 1, raw + dir * TICK / PER_DESKTOP));
}
function end() {
    cube = false;
    if (!held) return;
    held = false;
    var d = effects.desktops[Math.round(raw)];
    if (d && d !== effects.currentDesktop) effects.currentDesktop = d;
}
registerShortcut("Finger Right", "Desktop picker: right", "", function () { tick(1); });
registerShortcut("Finger Left", "Desktop picker: left", "", function () { tick(-1); });
registerShortcut("Finger End", "Desktop picker: fingers lifted", "", end);
