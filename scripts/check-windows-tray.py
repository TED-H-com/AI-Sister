"""Exercise the shipped WebView2 windows and native tray on a fresh hosted runner."""
import ctypes.wintypes
import os
from pathlib import Path
import subprocess
import sys
import time

from pywinauto import Desktop, mouse
import win32gui as gui
import win32process
import win32con as key


def until(probe, label):
    deadline = time.monotonic() + 25
    while time.monotonic() < deadline:
        value = probe()
        if value:
            return value
        time.sleep(0.1)
    gui.EnumWindows(lambda h, _: print(gui.GetClassName(h), gui.GetWindowText(h))
                    if win32process.GetWindowThreadProcessId(h)[1] == app.pid else True, None)
    raise RuntimeError(f"Timed out waiting for {label}")


def window(name):
    def lookup():
        matches = []

        def visit(hwnd, _):
            if gui.GetClassName(hwnd) == name and win32process.GetWindowThreadProcessId(hwnd)[1] == app.pid:
                matches.append(hwnd)
            return True

        gui.EnumWindows(visit, None)
        return next(iter(matches), None)
    return until(lookup, name)


def tray(label):
    # tray-icon 0.24 posts 6002 with WM_RBUTTONUP. Walk the actual popup menu.
    gui.PostMessage(window("tray_icon_app"), 6002, 0, key.WM_RBUTTONUP)
    popup = window("#32768")
    menu = until(lambda: gui.SendMessage(popup, 0x1E1, 0, 0), "MN_GETHMENU")
    names = []
    for index in range(gui.GetMenuItemCount(menu)):
        name = ctypes.create_unicode_buffer(256)
        ctypes.windll.user32.GetMenuStringW(ctypes.c_void_p(menu), index, name, 256, key.MF_BYPOSITION)
        names.append(name.value)
    target = next((i for i, name in enumerate(names) if name.startswith(label)), None)
    if target is None:
        raise RuntimeError(f"{label} absent from {names}")
    rect = ctypes.wintypes.RECT()
    if not ctypes.windll.user32.GetMenuItemRect(None, ctypes.c_void_p(menu), target, ctypes.byref(rect)):
        raise RuntimeError("Menu item has no bounds")
    mouse.click(coords=((rect.left + rect.right) // 2, (rect.top + rect.bottom) // 2))
    until(lambda: not gui.IsWindow(popup), "menu closed")
    print("tray", label, flush=True)


def find_window(title):
    hwnd = until(lambda: gui.FindWindow("Tauri Window", title), title)
    assert win32process.GetWindowThreadProcessId(hwnd)[1] == app.pid
    return Desktop(backend="uia").window(handle=hwnd).wrapper_object()


def controls(win):
    return {item.window_text(): item for item in win.descendants() if item.window_text()}


def verify():
    window("tray_icon_app")
    pet = find_window("AI-Sister")

    def ready(name, sheet=None):
        current = controls(pet)
        if sheet and f"同意書 {sheet} / 4" not in current:
            return None
        if name == "CLI 登入與用量" and "收起" in current:
            return None
        button = current.get(name)
        return button if button and button.is_enabled() else None

    try:
        # Invoke each action exactly once. The same disabled button can stay in
        # the UIA tree throughout a slow save. Wait for the next sheet instead.
        until(lambda: ready("就她"), "first-run persona").invoke()
        for sheet in range(1, 5):
            decline = until(lambda: ready("不同意", sheet), f"consent {sheet}")
            decline.invoke()
            print("declined consent", sheet, flush=True)
        until(lambda: ready("收起"), "consent completion").invoke()
        toggle = until(lambda: ready("CLI 登入與用量"), "CLI panel")
        toggle.click_input()

        def loaded():
            current = controls(pet)
            return "重新查詢" in current and any("claude" in row and "尚未查詢" not in row for row in current)
        until(loaded, "CLI rows")
        start = time.monotonic()
        samples = 0
        while time.monotonic() - start < 16:
            current = controls(pet)
            assert "重新查詢" in current and not any("查詢已停止" in row for row in current)
            samples += 1
            time.sleep(0.5)
        assert samples >= 3 and loaded()
        assert not any("查詢已停止" in row for row in controls(pet))
        print(f"CLI remained open for 16s ({samples} samples)", flush=True)
    except Exception:
        print([(name[:50], w.element_info.control_type) for name, w in controls(pet).items()][:40])
        raise
    tray("設定")
    settings = find_window("AI-Sister 設定")
    button = until(lambda: controls(settings).get("重新查詢看板"), "refresh button")
    until(button.is_enabled, "initial enabled")
    for action, stopped in [("全部停止", True), ("解除全停", False)]:
        start = time.monotonic()
        tray(action)

        def matched():
            current = controls(settings)
            return (any("全停中" in label for label in current) == stopped
                    and current["重新查詢看板"].is_enabled() != stopped)
        until(matched, "tray state")
        elapsed = time.monotonic() - start
        print(f"stopped={stopped}, refresh disabled={stopped}, elapsed={elapsed:.2f}s")
        assert elapsed < 5


if __name__ == "__main__":
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        sys.exit("Requires a disposable GitHub-hosted runner")
    if not __debug__:
        sys.exit("Run with assertions enabled")
    config = Path(os.environ["APPDATA"]) / "ted-h/AI-Sister/config/config.toml"
    config.parent.mkdir(exist_ok=True, parents=True)
    with config.open("x") as f:
        f.write("[shell.usage]\npublic_status_enabled = true\n")
    app = subprocess.Popen([sys.argv[1]])
    try:
        verify()
    finally:
        app.terminate()
        app.wait(timeout=10)
        config.unlink()
