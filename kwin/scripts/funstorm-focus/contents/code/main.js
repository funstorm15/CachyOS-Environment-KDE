// After a desktop switch or a closed window KWin gives the focus to the topmost surface under the
// mouse. linPixel's glass layers are larger than the notch and take no input, so with the mouse
// there nothing got the focus, and hovering did not help because the mouse was already "inside"
// the window. When no window has the focus, give it to the one under the mouse, else the top one.
function usable(w) {
    if (!w || !w.normalWindow && !w.dialog || w.minimized || !w.wantsInput || w.deleted) return false;
    if (w.onAllDesktops) return true;
    const cur = workspace.currentDesktop;
    return w.desktops.some(function (d) { return d.id === cur.id; });
}
function under(w, p) {
    const g = w.frameGeometry;
    return p.x >= g.x && p.y >= g.y && p.x < g.x + g.width && p.y < g.y + g.height;
}
function check() {
    const a = workspace.activeWindow;
    if (a && !a.desktopWindow) return;          // a window, the launcher or an open panel has it
    const all = workspace.stackingOrder.filter(usable);
    const p = workspace.cursorPos;
    for (let i = all.length - 1; i >= 0; i--) {
        if (under(all[i], p)) { workspace.activeWindow = all[i]; return; }
    }
    if (!a && all.length) workspace.activeWindow = all[all.length - 1];
}
const timer = new QTimer();
timer.singleShot = true;
timer.interval = 50;
timer.timeout.connect(check);
workspace.currentDesktopChanged.connect(function () { timer.start(); });
workspace.windowRemoved.connect(function () { timer.start(); });
workspace.windowActivated.connect(function (w) { if (!w) timer.start(); });

// 4-finger swipe: take the active window to the neighbouring desktop, stopping at the first and last.
function take(step) {
    const w = workspace.activeWindow, d = workspace.desktops;
    if (!w || !w.normalWindow || w.onAllDesktops) return;
    const cur = workspace.currentDesktop;
    const i = d.findIndex(function (x) { return x.id === cur.id; }) + step;
    if (i < 0 || i >= d.length) return;
    w.desktops = [d[i]];
    workspace.currentDesktop = d[i];
    workspace.activeWindow = w;
}
registerShortcut("Take Window Right", "Take window to the next desktop", "", function () { take(1); });
registerShortcut("Take Window Left", "Take window to the previous desktop", "", function () { take(-1); });

// The picker itself (funstorm-picker.service) listens for this shortcut on the session bus.
registerShortcut("Wallpaper Picker", "Wallpaper picker", "", function () {});
