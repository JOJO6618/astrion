"""Send real calls through windows-cua.mjs. Host revalidates every outgoing request."""
import json
import subprocess as sp
import sys
from desktop_state import state
from targets import HERE, Cua, Path, application, tempfile, time, gui, wait_for


class Host:
    def __init__(self,client,t,log):
        self.client=client
        self.t=t
        self.log=log
        self.elements=[]
        self.node=sp.Popen(['node',HERE/'bridge.mjs'],stdin=sp.PIPE,stdout=sp.PIPE,creationflags=sp.CREATE_NO_WINDOW)

    def close(self):
        self.node.stdin.close()
        self.node.wait(timeout=4)

    def call(self,op,**kw):
        self.t.check()
        bounds=gui.GetWindowRect(self.t.h)
        def send(msg):
            self.node.stdin.write(json.dumps(msg,ensure_ascii=False).encode()+b'\n')
            self.node.stdin.flush()
        send(dict(op=op,args=dict(**self.t.window,**kw),chromium=gui.GetClassName(self.t.h)=='Chrome_WidgetWin_1'))
        while True:
            cmd=json.loads(self.node.stdout.readline())
            if cmd.get('done'):
                if op=='get_window_state' and cmd['error']:
                    raise RuntimeError(cmd.get('reason','invalid response'))
                return cmd
            self.t.check()
            params=cmd['args']
            if cmd['op']!=op or any(params.pop(k)!=v for k,v in self.t.window.items()):
                raise RuntimeError('identity mismatch')
            mode=params.get('delivery_mode')
            item={'op':op,'mode':mode}
            self.log.append(item)
            if mode=='foreground':
                item['wts']=state()
                if item['wts']!='unlocked':
                    item['blocked']='session_'+item['wts']
                    send({'stop':item['blocked']})
                    continue
            if op!='get_window_state':
                if bounds!=gui.GetWindowRect(self.t.h) or gui.IsIconic(self.t.h):
                    raise RuntimeError('bounds changed')
                if params.get('element_token')!=kw.get('element_token'):
                    raise RuntimeError('target control changed')
            start=time.monotonic()
            r=self.client.call(op,self.t.window,**params)
            d=r.get('structuredContent',{})
            item.update(ms=round((time.monotonic()-start)*1000),error=bool(r.get('isError')))
            if op=='get_window_state':
                self.elements=d.get('elements',[])
                item.update(count=len(self.elements),degraded=bool(d.get('degraded')),budget=params.get('timeout_ms',1000),web=sum(bool(e.get('in_web_content')) for e in self.elements))
            else:
                item.update(effect=d.get('effect'),code=d.get('code'),route=d.get('route'),recommendation=(d.get('escalation') or {}).get('recommended'))
            send({'isError':r.get('isError',False),'structuredContent':d})

    def observe(self):
        self.call('get_window_state',tree_format='elements',include_screenshot=False,include_accessibility_tree=True,max_elements=800,screenshot_format='png')

    def control(self,selector):
        matches=[e for e in self.elements if (e.get('label')==selector or e.get('automation_id')==selector) and not e.get('is_password') and e.get('enabled',True)]
        if len(matches)!=1 or not matches[0].get('element_token'):
            raise RuntimeError('no unique control: '+selector)
        return matches[0]

    def action(self,label,op='click',**kw):
        control=self.control(label)
        if op=='click' and 'action' not in kw:
            kw.setdefault('button','left')
            kw.setdefault('count',1)
        reply=self.call(op,element_token=control['element_token'],**kw)
        time.sleep(.3)
        self.observe()
        return reply


def web(host,checks):
    def title(value):
        return bool(wait_for(lambda:value in gui.GetWindowText(host.t.h),.5))
    def available(label):
        return any(e.get('label')==label for e in host.elements)
    checks['page_ready']=available('ButtonWeb417')
    if not checks['page_ready']:
        return
    host.action('CustomWeb417')
    checks['menu_open']=title('Open417') and available('ActionWeb417')
    if checks['menu_open']:
        host.action('ActionWeb417')
        checks['menu_done']=title('Done417') and not available('ActionWeb417')
        if not checks['menu_done']:
            return
    r=host.action('ContextWeb417',button='right')
    checks['right_click']=r.get('reason') or ('failed' if r['error'] else r['delivery'])
    checks['context_open']=title('Open417') and available('ActionWeb417')
    if checks['context_open']:
        host.action('ActionWeb417')
        checks['context_done']=title('Done417')
    host.action('SelectWeb417',action='expand')
    checks['list_expanded']=available('Select417')
    if checks['list_expanded']:
        r=host.action('SelectWeb417','press_key',key='down')
        checks['down']=r.get('reason') or r.get('delivery')
        if not r['error'] and available('Select417'):
            host.action('SelectWeb417','press_key',key='return')
    checks['selection']=title('Select417') and host.control('SelectWeb417').get('value')=='Select417'


def office(host,checks):
    doc=host.t.doc
    checks['font_and_size']=bool(host.control('Font') and host.control('FontSize'))
    if doc.Application.Selection.Text!='Astrion':
        raise RuntimeError('selection changed')
    before=doc.Range(0,7).Font.Bold
    host.action('Bold')
    checks['bold']=doc.Range(0,7).Font.Bold!=before
    if checks['bold']:
        host.action('Bold')
        checks['reverted']=doc.Range(0,7).Font.Bold==before
    checks['intact']=doc.Content.Text.strip()=='AstrionProbe417'


def main(kind):
    info={'app':kind,'wts':state(),'calls':[],'checks':{}}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root=Path(tmp)
            with Cua(root) as c,application(kind,root) as target:
                assert c.init()['version']=='0.76.3'
                host=Host(c,target,info['calls'])
                try:
                    host.observe()
                    (office if kind=='word' else web)(host,info['checks'])
                finally:
                    host.close()
    except Exception as error:
        info['error']=type(error).__name__
        print(kind,ascii(str(error))[:125],flush=True)
    print(kind,info['wts'],info['checks'],[(i['op'],i.get('code'),i.get('mode')) for i in info['calls'] if i.get('error')],flush=True)
    (HERE/(kind+'-final.json')).write_text(json.dumps(info,indent=2)+'\n',encoding='utf8')


if __name__=='__main__':
    for kind in sys.argv[1:]:
        main(kind)
