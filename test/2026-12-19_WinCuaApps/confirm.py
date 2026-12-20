"""Independent checks for Word font metadata and Calculator mode restoration."""
from verify import Host, application, state, Cua, tempfile, Path, HERE, json
from targets import gui, windows
from calculator import probe


def font_probe():
    result={'calls':[],'wts':state()}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root=Path(folder)
        with Cua(root) as client,application('word',root) as t:
            client.init()
            host=Host(client,t,result['calls'])
            def actual():
                f=t.doc.Range(0,7).Font
                return f.Name,f.NameFarEast,f.Size,f.Bold,f.Italic
            try:
                host.observe()
                before=actual()
                children=set(windows(t.pid))
                host.action('Font',action='expand')
                result['new_window']=any(gui.GetClassName(h)=='Net UI Tool Window' for h in set(windows(t.pid))-children)
                result['list_items']=sum(e['role']=='ListItem' for e in host.elements)
                result['range_font_equal']=actual()==before
                result['body_equal']=t.doc.Content.Text.strip()=='AstrionProbe417'
            finally:
                host.close()
    return result


def calc_probe():
    result={'wts':state()}
    try:
        probe(result)
    except RuntimeError as error:
        result['initial_error']=str(error)[:80]
    finally:
        if 'before' in result and not result.get('restored'):
            probe(result,True)
    return result


if __name__=='__main__':
    for app,fn in [('calc',calc_probe),('font',font_probe)]:
        record=fn()
        (HERE/(app+'-confirm.json')).write_text(json.dumps(record,indent=2)+'\n')
        print(app,ascii({k:v for k,v in record.items() if not k.endswith('calls')}),flush=True)
