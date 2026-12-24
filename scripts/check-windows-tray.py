"""Exercise the shipped WebView2 windows and native tray on a fresh hosted runner."""
import os
from pathlib import Path
import subprocess
import sys
import time
import urllib.request

from playwright.sync_api import sync_playwright
import win32gui as gui
import win32process
import win32con as key
import win32api


def until(probe, label):
    deadline = time.monotonic() + 25
    while time.monotonic() < deadline:
        value = probe()
        if value:
            return value
        time.sleep(0.1)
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
    import ctypes
    names = []
    for index in range(gui.GetMenuItemCount(menu)):
        name = ctypes.create_unicode_buffer(256)
        ctypes.windll.user32.GetMenuStringW(ctypes.c_void_p(menu), index, name, 256, key.MF_BYPOSITION)
        names.append(name.value)
    selectable = [name for name in names if name]
    target = next((i for i, name in enumerate(selectable) if name.startswith(label)), None)
    if target is None:
        raise RuntimeError(f"{label} absent from {names}")
    for vk in [key.VK_HOME] + [key.VK_DOWN] * target + [key.VK_RETURN]:
        win32api.keybd_event(vk, 0, 0, 0)
        win32api.keybd_event(vk, 0, key.KEYEVENTF_KEYUP, 0)
        time.sleep(0.06)
    print("tray", label, flush=True)


def ready():
    try:
        with urllib.request.urlopen("http://127.0.0.1:9222/json/version", timeout=1) as response:
            return response.status == 200
    except OSError:
        return False


def verify():
    try:
        until(ready, "WebView2")
    except RuntimeError:
        print("desktop exit", app.poll())
        gui.EnumWindows(lambda h, _: print(gui.GetClassName(h), gui.GetWindowText(h))
                        if win32process.GetWindowThreadProcessId(h)[1] == app.pid else True, None)
        for log in config.parent.parent.rglob("desktop.log"):
            print(log.read_text(encoding="utf-8", errors="replace")[-2000:])
        raise
    with sync_playwright() as pw:
        browser = pw.chromium.connect_over_cdp("http://127.0.0.1:9222")
        def page(path):
            return until(lambda: next((p for c in browser.contexts for p in c.pages
                                      if "tauri.localhost" in p.url and p.url.endswith(path)), None), path)
        print([p.url for c in browser.contexts for p in c.pages])
        pet = page("/")
        pet.locator("[data-cli-status] summary").click()
        pet.wait_for_function("""() => document.querySelector('[data-cli-status]').open &&
            !document.querySelector('[data-cli-refresh]').disabled &&
            !document.querySelector('[data-cli-rows]').textContent.includes('尚未查詢')""")
        pet.evaluate("""() => {
          window.ticks = 0;
          return window.__TAURI__.event.listen('master-stop-changed', e => {
            if (e.payload === 'clear') window.ticks++;
          }).then(() => true);
        }""")
        start = time.monotonic()
        pet.wait_for_function("() => window.ticks >= 3")
        elapsed = time.monotonic() - start
        assert elapsed > 10 and pet.locator("[data-cli-status]").evaluate("e => e.open")
        assert "查詢已停止" not in pet.locator("[data-cli-rows]").inner_text()
        print(f"CLI remained open for {elapsed:.1f}s through three clear events", flush=True)
        tray("設定")
        settings = page("settings.html")
        settings.wait_for_function("""() => document.querySelector('[data-usage-public-enabled]').checked &&
                                      !document.querySelector('[data-usage-refresh]').disabled""")
        for action, stopped in [("全部停止", True), ("解除全停", False)]:
            start = time.monotonic()
            tray(action)
            settings.wait_for_function("""expected => document.querySelector('[data-usage-state]')
                .textContent.includes('全停中') === expected &&
                document.querySelector('[data-usage-refresh]').disabled === expected""",
                arg=stopped, timeout=4500)
            print(f"stopped={stopped}, refresh disabled={stopped}, elapsed={time.monotonic()-start:.2f}s")


if __name__ == "__main__":
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        sys.exit("Requires a disposable GitHub-hosted runner")
    config = Path(os.environ["APPDATA"]) / "ted-h/AI-Sister/config/config.toml"
    config.parent.mkdir(exist_ok=True, parents=True)
    with config.open("x") as f:
        f.write("[shell.usage]\npublic_status_enabled = true\n")
    env = dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222")
    app = subprocess.Popen([sys.argv[1]], env=env)
    try:
        verify()
    finally:
        app.terminate()
        app.wait(timeout=10)
        config.unlink()
