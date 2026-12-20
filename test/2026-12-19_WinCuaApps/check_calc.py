"""Restore a recorded mode in a newly opened calculator if the earlier run was interrupted."""
import json
from run_apps import HERE,run


def restore(s,results):
    expected=json.loads((HERE/'calc.json').read_text())['checks']['original_mode']
    def current():
        return [e.get('automation_id') for e in s.elements if e['role']=='ListItem' and e.get('selected') and e.get('automation_id') not in ('ContentPresenter',None)]
    s.click_id('TogglePaneButton')
    results['before']=current()
    if current()==['Standard'] and expected!='Standard':
        s.click_id(expected)
        s.click_id('TogglePaneButton')
    results['after']=current()
    results['restored']=current()==[expected]
    s.click_id('TogglePaneButton')


if __name__=='__main__':
    row=run('calc',restore)
    (HERE/'mode.json').write_text(json.dumps(row,indent=2)+'\n')
