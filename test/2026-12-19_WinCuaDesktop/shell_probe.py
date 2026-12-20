"""Read-only UIA counts on the current Windows shell. No screenshots or interaction."""
import json
import re
import subprocess as sp
import os
from pathlib import Path
import tempfile
import psutil
import win32gui as gui
from desktop import owner, require, state
from client import DesktopClient, HERE


def observe(c: DesktopClient, hwnd: int) -> dict:
    require(state() == 'unlocked' and gui.IsWindowVisible(hwnd), 'unavailable')
    pid = owner(hwnd)
    proc = psutil.Process(pid)
    require((Path(os.environ['WINDIR'])/'explorer.exe').samefile(proc.exe()), 'unexpected shell owner')
    result = c.request('list_windows', pid=pid)
    listed = any(w['window_id'] == hwnd for w in (result.get('structuredContent') or {}).get('windows', []))
    require(proc.is_running() and owner(hwnd) == pid and state() == 'unlocked', 'shell changed')
    r = c.request('get_window_state',pid=pid,window_id=hwnd,include_screenshot=False,
                  include_accessibility_tree=True,tree_format='elements',max_elements=500,timeout_ms=6000)
    require(not any(i.get('type') == 'image' for i in r['content']), 'unexpected screenshot')
    data = r.get('structuredContent') or {}
    code = data.get('code')
    if not re.fullmatch('[a-z_]{2,64}',str(code)):
        code = None
    err = ' '.join(t.get('text','') for t in r['content'] if r.get('isError')).lower()
    hints = [k for k in ('window not found','not visible','cloaked','not eligible','not a valid','not in',
                        'no window with window_id','no content produced','not found','access denied','timeout','unsupported','tool window','invalid window',
                        'not available','not a user','target','excluded','protected') if k in err]
    elements = data.get('elements',[])
    return dict(blank_title=not gui.GetWindowText(hwnd).strip(), code=code, hints=hints, listed=listed, list_error=bool(result.get('isError')), tree_error=bool(r.get('isError')),
                elements=len(elements), buttons=sum(e.get('role')=='Button' for e in elements),
                listitems=sum(e.get('role')=='ListItem' for e in elements),
                tray_hint=any(any(h in str(e) for h in ('SystemTray','TrayNotifyWnd','通知区域','系统托盘')) for e in elements))


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp, DesktopClient(Path(tmp)) as c:
        c.init()
        report = {}
        for key, cls in [('taskbar','Shell_TrayWnd'),('desktop','Progman')]:
            h = gui.FindWindow(cls,None)
            report[key] = observe(c,h) if h and gui.IsWindowVisible(h) else None
    if report.get('taskbar'):
        hwnd = gui.FindWindow('Shell_TrayWnd', None)
        require(state() == 'unlocked' and (Path(os.environ['WINDIR'])/'explorer.exe').samefile(
            psutil.Process(owner(hwnd)).exe()), 'shell changed')
        script = """
        $ErrorActionPreference='Stop'
        Add-Type -AssemblyName UIAutomationClient
        Add-Type -AssemblyName UIAutomationTypes
        $bar=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]@HWND@)
        if ($bar.Current.ClassName -ne 'Shell_TrayWnd') {throw 'changed'}
        $all=$bar.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
        $all.Count
        @($all | Where-Object {$_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button'}).Count
        @($all | Where-Object {$_.Current.ClassName -match 'SystemTray|TrayNotifyWnd'}).Count
        """
        counts = sp.check_output(['powershell.exe','-NoProfile','-NonInteractive','-Command',
                                  script.replace('@HWND@',str(hwnd))], timeout=12, creationflags=sp.CREATE_NO_WINDOW)
        report['system_uia'] = dict(zip(('descendants','buttons','tray_class_matches'),map(int,counts.split()),strict=True))
    print(report)
    (HERE/'shell-results.json').write_text(json.dumps(report,indent=2)+'\n',encoding='utf8')
