"""A/B test stock Cua on the same two synthetic apps. No desktop-wide inventory."""
from cua_mcp import Cua
from probe import (HERE,DESKTOP,compile_fixture,Path,tempfile,sp,base64,io,Image,
                   gui,os,json,time,owner)


class Test:
    def __init__(self, client, pid, hwnd):
        self.client=client
        self.target={'pid':pid,'window_id':hwnd}
        self.report=[]

    def call(self, op, **args):
        start=time.perf_counter()
        r=self.client.call(op,self.target,**args)
        data=r.get('structuredContent') or {}
        row={'op':op,'ms':round((time.perf_counter()-start)*1000), 'error':bool(r.get('isError') or data.get('refusal') or data.get('ok') is False)}
        if row['error']:
            row['reason']=next((v['text'][:155] for v in r.get('content',[]) if v['type']=='text'),'refused')
        for k in ('delivery_mode','delivery_method','method','verified','degraded','status','background_input'):
            if k in data and isinstance(data[k],(str,bool)):
                row[k]=data[k]
        if op=='get_window_state' and not row['error']:
            assert all(data.get(k)==v for k,v in self.target.items())
            items=data.get('elements',[])
            row.update(elements=len(items),buttons=sum(i.get('label')=='Probe OK' for i in items),
                       edits=sum(i.get('role')=='Edit' and not i.get('is_password') for i in items),
                       protected=sum(bool(i.get('is_password')) for i in items),complete=data.get('elements_complete'))
            for v in r.get('content',[]):
                if v['type']=='image':
                    image=Image.open(io.BytesIO(base64.b64decode(v['data'])))
                    row.update(format=image.format,size=image.size)
                    image.verify()
        self.report.append(row)
        return data

    def snapshot(self, image=False, mac=False):
        args=dict(include_accessibility_tree=True,include_screenshot=image,tree_format='elements',max_elements=400)
        if mac:
            args['screenshot_format']='png'
        return self.call('get_window_state',**args).get('elements',[])

    def act(self,op,items,**kwargs):
        controls=[e for e in items if e.get('role')=='Button' and e.get('label')=='Probe OK'] if op=='click' else [e for e in items if e.get('role')=='Edit' and not e.get('is_password')]
        if not controls or not controls[0].get('element_token'):
            self.report.append({'skipped':op,'reason':'no matching token'})
            return
        if len(controls)>1 and not all(e.get('frame')==controls[0].get('frame') for e in controls):
            raise RuntimeError('ambiguous test control')
        self.call(op,element_token=controls[0]['element_token'],**kwargs)
        time.sleep(.25)


def native(client,exe):
    p=sp.Popen([exe],stdin=sp.PIPE,stdout=sp.PIPE,text=True,creationflags=sp.CREATE_NO_WINDOW)
    def cmd(op):
        print(op,file=p.stdin,flush=True)
        return p.stdout.readline().strip()
    def read():
        s=cmd('state').split(' ')
        return int(s[0]),base64.b64decode(s[6]).decode('utf-16-le')
    try:
        h,cover,edit,button,*_=map(int,p.stdout.readline().split())
        a=Test(client,p.pid,h)
        cmd('cover')
        time.sleep(.2)
        a.snapshot(True,True)
        first=a.snapshot(True)
        value='星河 Astrion 42 🧪'
        a.act('set_value',first,value=value)
        filled=read()[1]==value
        cmd('cover')
        time.sleep(.12)
        a.act('click',a.snapshot(),button='left',count=1,delivery_mode='background')
        clicked=read()[0]
        cmd('cover')
        time.sleep(.12)
        a.act('type_text',a.snapshot(),text='测试甲',delivery_mode='background')
        typed=read()[1]
        time.sleep(.3)
        return {'calls':a.report,'set_exact':filled,'click_count':clicked,'typed_contains':'测试甲' in typed,
                'typed_appended':typed==value+'测试甲','final_click_count':read()[0], 'unchanged_after_delay':read()[1]==typed}
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=3)


def electron(client,folder):
    folder.mkdir()
    env=dict(os.environ,PROBE_DATA=str(folder))
    env.pop('ELECTRON_RUN_AS_NODE',None)
    p=sp.Popen([DESKTOP/'node_modules/electron/dist/electron.exe','--user-data-dir='+str(folder),HERE/'fixture.cjs'],
               env=env,stdout=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW)
    def status(op):
        if op!='ready':
            (folder/('do-'+op)).touch()
        deadline=time.monotonic()+7
        while time.monotonic()<deadline:
            try:
                return json.loads((folder/op).read_text(encoding='utf8'))
            except (FileNotFoundError,json.JSONDecodeError):
                time.sleep(.04)
        raise TimeoutError(op)
    try:
        ready=status('ready')
        assert ready['pid']==p.pid and owner(ready['h'])==p.pid
        a=Test(client,p.pid,ready['h'])
        def exercise():
            items=a.snapshot(True)
            a.act('set_value',items,value='UIA-中文')
            a.act('click',a.snapshot(),button='left',count=1,delivery_mode='background')
        time.sleep(.35)
        exercise()
        before=status('enable')
        time.sleep(.65)
        exercise()
        after=status('check')
        return {'version':ready['version'],'a11y_start':ready['a11y'],'calls':a.report,
                'before_enable':{'exact':before['exact'],'clicks':before['clicks']},
                'after_enable':{'exact':after['exact'],'click_delta':after['clicks']-before['clicks']}}
    finally:
        for k in ['enable','check','protect','quit']:
            (folder/('do-'+k)).touch()
        try:
            p.wait(timeout=5)
        except sp.TimeoutExpired:
            p.terminate()
            p.wait(timeout=3)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        exe=root/'Fixture.exe'
        compile_fixture(exe)
        report={'native':[]}
        for index in range(3):
            with Cua(root) as client:
                report['server']=client.init()
                report['tool_count']=len(client.tools)
                result=native(client,exe)
                report['native'].append(result)
                print(json.dumps(result) if not index else json.dumps({k:v for k,v in result.items() if k!='calls'}),flush=True)
            (HERE/'cua.json').write_text(json.dumps(report,indent=2)+'\n',encoding='utf8')
        with Cua(root) as client:
            client.init()
            report['electron']=electron(client,root/'shell')
            print(json.dumps(report['electron']))
        (HERE/'cua.json').write_text(json.dumps(report,indent=2)+'\n',encoding='utf8')
