"""Reproduce the earlier Electron text_input refusal through the actual JS adapter."""
from verify import Host, state, Cua, tempfile, Path, HERE, json, time
from targets import DESKTOP, sp, os, Target, wait_for, owner


def measure():
    result={'wts':state(),'calls':[]}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root=Path(folder)
        profile=root/'shell'
        profile.mkdir()
        fixture=HERE.parent/'2026-12-19_WinComputerProbe/fixture.cjs'
        env=dict(os.environ,PROBE_DATA=str(profile))
        env.pop('ELECTRON_RUN_AS_NODE',None)
        p=sp.Popen([DESKTOP/'node_modules/electron/dist/electron.exe','--user-data-dir='+str(profile),fixture],env=env,stdout=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW)
        try:
            assert wait_for(lambda:(profile/'ready').is_file())
            ready=json.loads((profile/'ready').read_text())
            assert ready['pid']==p.pid==owner(ready['h'])
            with Cua(root) as c:
                assert c.init()['version']=='0.76.3'
                target=Target('electron',ready['h'],'Synthetic Electron probe')
                host=Host(c,target,result['calls'])
                try:
                    host.observe()
                    edit,=[e for e in host.elements if e['role']=='Edit' and not e.get('is_password')]
                    reply=host.call('type_text',element_token=edit['element_token'],literal=True,text='UIA-中文')
                    result['reply']=reply
                    time.sleep(.45)
                    (profile/'do-audit').touch()
                    assert wait_for(lambda:(profile/'audit').is_file())
                    result['exact']=json.loads((profile/'audit').read_text())['exact']
                finally:
                    host.close()
        finally:
            for k in ['enable','check','protect','quit']:
                (profile/('do-'+k)).touch()
            try:
                p.wait(timeout=5)
            except sp.TimeoutExpired:
                p.terminate()
                p.wait(timeout=3)
    return result


if __name__=='__main__':
    row=measure()
    print(row)
    (HERE/'text-final.json').write_text(json.dumps(row,indent=2)+'\n')
