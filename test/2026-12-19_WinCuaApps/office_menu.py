"""Compare real Word font dropdowns on an unsaved, independent test document."""
from verify import Host, application, state, Cua, tempfile, Path, HERE, json, gui, time
from targets import windows


def measure(command):
    log=[]
    result={'control':command,'session':state(),'calls':log}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        root=Path(folder)
        with Cua(root) as client,application('word',root) as t:
            client.init()
            host=Host(client,t,log)
            try:
                host.observe()
                element=host.control(command)
                if 'expand' not in element.get('actions',[]) or t.doc.Application.Selection.Text!='Astrion':
                    raise RuntimeError('control scope')
                baseline=set(windows(t.pid))
                count=lambda:sum(e['role']=='ListItem' for e in host.elements)
                result['before']=count()
                row=host.action(command,action='expand')
                result['new_windows']=[gui.GetClassName(h) for h in windows(t.pid) if h not in baseline]
                result['after']=count()
                result['expanded']=host.control(command).get('expanded')
                result['field_unchanged']=host.control(command).get('value')==element.get('value')
                result['doc_intact']=t.doc.Content.Text.strip()=='AstrionProbe417'
                result['accepted']=not row['error']
            finally:
                host.close()
    return result


if __name__=='__main__':
    output=[]
    for command in ('FontSize','Font'):
        try:
            result=measure(command)
            print({k:v for k,v in result.items() if k!='calls'},flush=True)
            output.append(result)
        except Exception as error:
            print(type(error).__name__,ascii(str(error))[:90],flush=True)
            output.append({'control':command,'error':type(error).__name__})
        (HERE/'word-menu.json').write_text(json.dumps(output,indent=2)+'\n')
