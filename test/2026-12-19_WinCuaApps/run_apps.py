"""Real app tests, target readback takes precedence over MCP receipt."""
import json
import re
from targets import HERE, Cua, Path, application, tempfile, time, sys, gui, wait_for
from adapter import Session


def calc(s, results):
    def selected():
        choices=[e['automation_id'] for e in s.elements if e['role']=='ListItem' and e.get('selected') and e.get('automation_id') not in (None,'ContentPresenter')]
        if len(choices)!=1:
            raise RuntimeError('cannot preserve calculator mode')
        return choices[0]
    def has(key):
        return any(e.get('automation_id')==key for e in s.elements)
    s.click_id('TogglePaneButton')
    orig=selected()
    results['original_mode']=orig
    try:
        s.click_id('Standard' if orig!='Standard' else 'TogglePaneButton')
        if not has('plusButton'):
            print('calc ids',[e.get('automation_id') for e in s.elements][:45],flush=True)
            return
        for key in ('num2Button','plusButton','num3Button','equalButton'):
            row=s.click_id(key)
            if row.get('error'):
                break
        output=[e.get('label','') for e in s.elements+s.obs if isinstance(e,dict) and e.get('automation_id')=='CalculatorResults']
        results['sum_5']=any(re.search(r'(?<!\d)5$',v.strip()) for v in output)
        if not results['sum_5']:
            print('result',ascii(output),ascii(str(s.obs))[:250])
    finally:
        s.read()
        if not has('Standard'):
            s.click_id('TogglePaneButton')
        if selected()!=orig:
            s.click_id(orig)
            s.click_id('TogglePaneButton')
        results['mode_restored']=selected()==orig
        s.click_id('TogglePaneButton')


def word(s,results):
    doc=s.t.doc
    def bold():
        return bool(doc.Range(0,7).Font.Bold)
    before=bold()
    results['found']={name:any(e.get('automation_id')==name for e in s.elements) for name in ('Bold','Font','FontSize')}
    if doc.Application.Selection.Text!='Astrion':
        raise RuntimeError('selection changed')
    s.click_id('Bold')
    results['bold_changed']=bold()!=before
    if results['bold_changed']:
        s.click_id('Bold')
        results['bold_restored']=bold()==before
    results['doc_intact']=doc.Content.Text.strip()=='AstrionProbe417'


def web(s,results):
    def title(value):
        return bool(wait_for(lambda:value in gui.GetWindowText(s.t.h),.7))
    def perform(label, button='left'):
        s.act('click',s.find(label=label),button=button,count=1)
        s.read()
    results['page_visible']=any(e.get('label')=='ButtonWeb417' for e in s.elements)
    if not results['page_visible']:
        return
    perform('CustomWeb417')
    results['menu_open']=title('Open417')
    if results['menu_open']:
        perform('ActionWeb417')
        results['menu_done']=title('Done417')
    perform('ContextWeb417','right')
    results['context_open']=title('Open417') and any(e.get('label')=='ActionWeb417' for e in s.elements)
    if results['context_open']:
        perform('ActionWeb417')
        results['context_done']=title('Done417')
    s.act('set_value',s.find(label='SelectWeb417'),value='Select417')
    s.read()
    results['select_changed']=title('Select417')
    results['select_readback']=s.find(label='SelectWeb417').get('value')=='Select417'


def run(kind,fn):
    record={'app':kind,'checks':{}}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            folder=Path(tmp)
            with application(kind,folder) as t, Cua(folder) as c:
                assert c.init()['version']=='0.76.3'
                s=Session(c,t)
                record['calls']=s.log
                s.observe()
                fn(s,record['checks'])
    except Exception as ex:
        record['error']=type(ex).__name__
        print(kind,ascii(str(ex))[:165],flush=True)
    print(kind,record['checks'],[(x['op'],x.get('delivery'),x.get('error')) for x in record.get('calls',[]) if x.get('error') or x.get('delivery')=='foreground'],flush=True)
    return record


if __name__=='__main__':
    for kind in sys.argv[1:]:
        row=run(kind,{'calc':calc,'word':word}.get(kind,web))
        (HERE/(kind+'.json')).write_text(json.dumps(row,indent=2)+'\n',encoding='utf8')
