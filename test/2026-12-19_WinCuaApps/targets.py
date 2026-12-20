"""Open only fresh test targets. No desktop-wide Cua query or persisted screenshots."""
import contextlib
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
import uuid

import psutil
import win32con
import win32gui as gui
import win32process

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent/'2026-12-19_WinComputerProbe'))
from cua_mcp import Cua
from probe import DESKTOP, owner

WEB = HERE.parent/'2026-12-18_后台菜单并发/web/index.html'
CHROME = Path(os.environ['ProgramFiles'])/'Google/Chrome/Application/chrome.exe'
EDGE = Path(os.environ['ProgramFiles(x86)'])/'Microsoft/Edge/Application/msedge.exe'
ELECTRON = DESKTOP/'node_modules/electron/dist/electron.exe'


def wait_for(predicate, seconds=10):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        result=predicate()
        if result:
            return result
        time.sleep(.1)
    return None


def windows(pid):
    found=[]
    def collect(h,_):
        if gui.IsWindowVisible(h) and owner(h)==pid:
            found.append(h)
    gui.EnumWindows(collect,None)
    return found


def fresh(names,prior,marker):
    for p in psutil.process_iter(['name','pid']):
        if p.pid in prior or (p.info['name'] or '').lower() not in names:
            continue
        for h in windows(p.pid):
            if marker in gui.GetWindowText(h) and (marker or gui.GetClassName(h) in ('ApplicationFrameWindow','Windows.UI.Core.CoreWindow','WinUIDesktopWin32WindowClass')):
                return h
    return None


class Target:
    def __init__(self,kind,h,marker):
        self.kind=kind
        self.h=h
        self.marker=marker
        self.pid=owner(h)
        self.process=psutil.Process(self.pid)
        self.window={'window_id':h,'pid':self.pid}
        self.file=None
        self.doc=None

    def valid(self):
        return (self.process.is_running() and owner(self.h)==self.pid and gui.IsWindowVisible(self.h)
                and self.marker in gui.GetWindowText(self.h))

    def check(self):
        if not self.valid():
            raise RuntimeError('target changed')


@contextlib.contextmanager
def application(kind,folder):
    prior=set(psutil.pids())
    marker='Astrion'+uuid.uuid4().hex[:10]
    file=folder/(marker+'.txt')
    target=proc=word=doc=None
    try:
        if kind in ('calc','notepad'):
            names={'calc':{'calculatorapp.exe','calculator.exe'},'notepad':{'notepad.exe'}}[kind]
            if any((p.info['name'] or '').lower() in names for p in psutil.process_iter(['name'])):
                raise RuntimeError('preexisting instance, skipped')
            if kind=='calc':
                marker=''
                proc=sp.Popen(['calc.exe'])
            else:
                file.write_text('AstrionProbe417',encoding='utf-8')
                proc=sp.Popen(['notepad.exe',str(file)])
            h=wait_for(lambda:fresh(names,prior,marker))
        elif kind=='word':
            from win32com.client import DispatchEx
            if any((p.info['name'] or '').lower()=='winword.exe' for p in psutil.process_iter(['name'])):
                raise RuntimeError('preexisting Word, skipped')
            word=DispatchEx('Word.Application')
            if word.Documents.Count:
                word=None
                raise RuntimeError('nonempty Word session')
            doc=word.Documents.Add()
            doc.Content.Text='AstrionProbe417'
            doc.ActiveWindow.Caption=marker
            word.Visible=True
            h=int(doc.ActiveWindow.Hwnd)
            if owner(h) in prior or psutil.Process(owner(h)).name().lower()!='winword.exe':
                raise RuntimeError('unexpected Word process')
            doc.Range(0,7).Select()
        elif kind in ('chrome','edge','electron'):
            marker='Matrix417 Web'
            profile=folder/'profile'
            args=[{'chrome':CHROME,'edge':EDGE,'electron':ELECTRON}[kind],'--user-data-dir='+str(profile),'--disable-background-networking','--no-first-run','--no-default-browser-check','--disable-sync','--disable-extensions']
            if kind=='electron':
                args.extend([HERE/'web.cjs',WEB])
            else:
                args.extend(['--app='+WEB.as_uri(),'--window-size=900,640'])
            env=dict(os.environ)
            env.pop('ELECTRON_RUN_AS_NODE',None)
            proc=sp.Popen(args,env=env,stdout=sp.DEVNULL,stderr=sp.DEVNULL)
            h=wait_for(lambda:next((w for w in windows(proc.pid) if marker in gui.GetWindowText(w)),None))
        else:
            raise ValueError(kind)
        if not h:
            raise RuntimeError('fresh target not found')
        target=Target(kind,h,marker)
        target.file=file
        target.doc=doc
        target.check()
        time.sleep(.5)
        yield target
    finally:
        if doc is not None:
            doc.Close(SaveChanges=0)
        if word is not None and not word.Documents.Count:
            word.Quit(SaveChanges=0)
        if target and kind!='word' and target.valid():
            if kind=='notepad':
                # Close only the current synthetic tab. Never dismiss a save prompt.
                if marker in gui.GetWindowText(target.h) and not gui.GetWindowText(target.h).startswith(('*','●')):
                    gui.PostMessage(target.h,win32con.WM_CLOSE,0,0)
            else:
                gui.PostMessage(target.h,win32con.WM_CLOSE,0,0)
            wait_for(lambda:not target.valid(),2)
        if proc and kind in ('chrome','electron','edge') and proc.poll() is None:
            try:
                proc.wait(timeout=3)
            except sp.TimeoutExpired:
                if str(folder/'profile') in ' '.join(psutil.Process(proc.pid).cmdline()):
                    proc.terminate()
                    proc.wait(timeout=3)
