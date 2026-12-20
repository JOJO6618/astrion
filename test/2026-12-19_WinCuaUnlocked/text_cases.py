"""Check target text, focus and physical pointer after each Cua request, before app exit."""
import sys
import json
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-19_WinCuaApps'))
from verify import Host, state, Cua
from targets import DESKTOP, sp, os, Target, wait_for, owner, gui


def test_case(replace: bool) -> dict:
    result={'wts':state(),'calls':[],'replace':replace}
    if result['wts']!='unlocked':
        return result
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root=Path(folder)
        profile=root/'shell'
        profile.mkdir()
        fixture=HERE.parent/'2026-12-19_WinComputerProbe/fixture.cjs'
        env=dict(os.environ,PROBE_DATA=str(profile))
        env.pop('ELECTRON_RUN_AS_NODE',None)
        p=sp.Popen([DESKTOP/'node_modules/electron/dist/electron.exe','--user-data-dir='+str(profile),fixture],env=env,stdout=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW)
        def audit():
            path=profile/'audit'
            path.unlink(missing_ok=True)
            (profile/'do-audit').touch()
            assert wait_for(lambda:path.is_file() and path.stat().st_size>0)
            data=json.loads(path.read_text())
            return {k:data[k] for k in ('exact','inserted','index','original','length','selected')}
        try:
            assert wait_for(lambda:(profile/'ready').is_file())
            ready=json.loads((profile/'ready').read_text())
            assert ready['pid']==p.pid==owner(ready['h']) and ready['original']
            with Cua(root) as c:
                assert c.init()['version']=='0.76.3'
                target=Target('electron',ready['h'],'Synthetic Electron probe')
                host=Host(c,target,result['calls'])
                def perform(op,**params):
                    host.observe()
                    edit,=[e for e in host.elements if e['role']=='Edit' and not e.get('is_password')]
                    before=gui.GetForegroundWindow()
                    point=gui.GetCursorPos()
                    reply=host.call(op,element_token=edit['element_token'],**params)
                    time.sleep(.35)
                    result[op]={'reply':reply,'same_foreground':before==gui.GetForegroundWindow(),
                                'started_in_background':before!=target.h,'same_pointer':point==gui.GetCursorPos(),
                                'readback':audit()}
                    return result[op]['readback']
                try:
                    if replace:
                        selected=perform('hotkey',keys=['ctrl','a'])
                        if selected['selected']!=4:
                            return result
                    perform('type_text',literal=True,text='UIA-中文')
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
    rows=[]
    for replace in (False,True)*int(sys.argv[1] if len(sys.argv)>1 else 1):
        row=test_case(replace)
        print({k:v for k,v in row.items() if k!='calls'},flush=True)
        rows.append(row)
        (HERE/'text-results.json').write_text(json.dumps(rows,indent=2)+'\n')
        if row['wts']!='unlocked':
            break
