"""Inspect only known controls, without logging desktop or personal content."""
from collections import Counter
import json
from targets import HERE, application, Cua, tempfile, Path, time, sys, gui


def tree(c,t,image=False):
    t.check()
    r=c.call('get_window_state',t.window,include_accessibility_tree=True,include_screenshot=image,tree_format='elements',max_elements=1100)
    d=r.get('structuredContent',{})
    if r.get('isError'):
        raise RuntimeError(str(d.get('refusal',{}).get('code','snap refused')))
    if not all(d.get(k)==v for k,v in t.window.items()):
        raise RuntimeError('identity mismatch')
    t.check()
    return d


def describe(kind):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        with application(kind,root) as t,Cua(root) as c:
            c.init()
            d=tree(c,t,True)
            time.sleep(.35)
            d2=tree(c,t)
            els=d2['elements']
            result={'app':kind,'class':gui.GetClassName(t.h),'counts':[len(d['elements']),len(els)],'roles':Counter(e['role'] for e in els),'obs':len(d2.get('observations',[])),'front':t.h==gui.GetForegroundWindow()}
            if kind=='calc':
                result['ids']=[e.get('automation_id') for e in els if e.get('automation_id')][:70]
                result['output']=[e for e in els if e.get('automation_id')=='CalculatorResults']
            elif kind in ('notepad','word'):
                result['controls']=[(e['role'],e.get('automation_id'),e.get('actions'),e.get('label') in ('字体','字号','Font','Font Size')) for e in els if e['role'] in ('Document','Edit','ComboBox')][:18]
                result['body']=any('AstrionProbe417' in str(e) for e in els)
            else:
                result['page']=[(e['role'],e.get('label'),e.get('actions')) for e in els if '417' in str(e.get('label',''))][:15]
            print(json.dumps(result),flush=True)


if __name__=='__main__':
    for name in sys.argv[1:]:
        try:
            describe(name)
        except Exception as ex:
            print(name,type(ex).__name__,ascii(str(ex))[:150],flush=True)
