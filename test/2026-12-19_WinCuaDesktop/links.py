"""Exercise Cua launch with ephemeral lab-only targets and distinct fixed arguments."""
import json
from pathlib import Path
import subprocess as sp
import tempfile
import time
import sys
import win32com.client
from client import DesktopClient, HERE

PROGRAM = r'''
using System;
using System.IO;
class Marker {
    static void Main(string[] args) {
        string root = AppDomain.CurrentDomain.BaseDirectory;
        string key = args.Length == 1 && (args[0]=="One" || args[0]=="Two" || args[0]=="Three") ? args[0] : "Unexpected";
        File.WriteAllText(Path.Combine(root,key+".txt"),Path.GetFullPath(".")==root.TrimEnd('\\') ? "cwd" : "other");
    }
}'''


def run(tmp: Path, direct: bool) -> dict:
    src, exe = tmp/'Marker.cs', tmp/'Two Entries.exe'
    src.write_text(PROGRAM, encoding='utf8')
    sp.run([r'C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe', '/nologo', '/target:winexe',
            '/out:'+str(exe), src], check=True)
    shell = win32com.client.Dispatch('WScript.Shell')
    report = {}
    for key in (('One','Two','Three') if direct else ('One','Two')):
        with DesktopClient(tmp) as c:
            c.init()
            if key != 'Three':
                path = tmp/(key+'.lnk')
                link = shell.CreateShortcut(str(path))
                link.TargetPath, link.Arguments, link.WorkingDirectory = str(exe), key, str(tmp)
                link.Save()
                saved = shell.CreateShortcut(str(path))
                if not exe.samefile(saved.TargetPath) or saved.Arguments != key:
                    raise ValueError('shortcut changed')
                print('equivalent path spelling', Path(saved.TargetPath) == exe)
                args = {'path':str(path)} if direct else {'path':str(exe), 'additional_arguments':[saved.Arguments]}
            else:
                args = {'launch_path':f'"{exe}" Three'}
            try:
                reply = c.request('launch_app', **args)
            except RuntimeError as exc:
                if not str(exc).startswith('Cua EOF'):
                    raise
                reply = {'isError':True, 'exit':c.io.wait(timeout=4)}
            marker = tmp/(key+'.txt')
            deadline = time.monotonic()+3
            while not marker.exists() and time.monotonic()<deadline:
                time.sleep(0.025)
            data = reply.get('structuredContent') or {}
            report[key] = dict(driver_exit=reply.get('exit'), error=bool(reply.get('isError')), pid=bool(data.get('pid')),
                               matched=marker.exists(), lab_cwd=marker.exists() and marker.read_text()=='cwd')
        report['unexpected'] = (tmp/'Unexpected.txt').exists()
    return report


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        direct = '--direct-lnk' in sys.argv
        result = run(Path(tmp), direct)
    print(result)
    (HERE/('links-results.json' if direct else 'args-results.json')).write_text(json.dumps(result,indent=2)+'\n',encoding='utf8')
