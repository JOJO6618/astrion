"""Scoped stdio harness for the original, unpatched Windows Cua 0.76.3."""
import json
import os
import queue
import subprocess as sp
import threading
import time
from pathlib import Path

DRIVER = Path(__file__).resolve().parents[2]/'_experiments/cua-win-0763/cua-driver.exe'


class Cua:
    def __init__(self, tmp: Path):
        env = {k:os.environ[k] for k in ('SystemRoot','WINDIR','PATH','COMSPEC','PATHEXT','SystemDrive') if k in os.environ}
        env.update(CUA_DRIVER_RS_TELEMETRY_ENABLED='false',DO_NOT_TRACK='1',CUA_TELEMETRY='0',CUA_DRIVER_EMBEDDED='1')
        for key in ('TEMP','TMP','HOME','USERPROFILE','LOCALAPPDATA','APPDATA'):
            env[key]=str(tmp)
        self.io=sp.Popen([DRIVER,'mcp','--direct','--embedded'],cwd=tmp,env=env,stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW)
        self.lines=queue.Queue()
        self.seq=0
        threading.Thread(target=self.read,daemon=True).start()

    def read(self):
        for line in self.io.stdout:
            self.lines.put(line)
        self.lines.put(None)

    def __enter__(self):
        return self

    def __exit__(self,*_):
        self.io.stdin.close()
        try:
            self.io.wait(timeout=5)
        except sp.TimeoutExpired:
            self.io.terminate()
            self.io.wait(timeout=3)

    def rpc(self,method,params):
        self.seq+=1
        row={'jsonrpc':'2.0','method':method,'params':params}
        if not method.startswith('notifications/'):
            row['id']=self.seq
        self.io.stdin.write(json.dumps(row,ensure_ascii=False).encode('utf8')+b'\n')
        self.io.stdin.flush()
        if 'id' not in row:
            return
        deadline=time.monotonic()+18
        while True:
            line=self.lines.get(timeout=max(.1,deadline-time.monotonic()))
            if not line:
                raise RuntimeError('Cua EOF '+str(self.io.poll()))
            answer=json.loads(line)
            if answer.get('id')==self.seq:
                if 'error' in answer:
                    raise RuntimeError(str(answer['error'])[:240])
                return answer['result']

    def init(self):
        info=self.rpc('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'Astrion','version':'1'}})['serverInfo']
        self.rpc('notifications/initialized',{})
        self.tools={t['name']:t['inputSchema'] for t in self.rpc('tools/list',{})['tools']}
        return info

    def call(self,name,window,**kw):
        from probe import owner
        if not window['pid'] or owner(window['window_id'])!=window['pid']:
            raise RuntimeError('stale test window')
        return self.rpc('tools/call',{'name':name,'arguments':dict(window,session='astrion-win-probe',**kw)})


if __name__=='__main__':
    import tempfile
    with tempfile.TemporaryDirectory() as tmp, Cua(Path(tmp)) as client:
        print(client.init())
        print(list(client.tools))
        for name in ('get_window_state','click','set_value','type_text','scroll','drag'):
            schema=client.tools.get(name,{})
            print(name,schema.get('required'),list(schema.get('properties',{})))
