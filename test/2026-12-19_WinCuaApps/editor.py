"""Edit only a selected, uniquely named Notepad test tab and confirm via file readback."""
from recheck import run
from targets import gui, time, wait_for


def editor(s,checks):
    expected='星河 Astrion 42'
    t=s.t
    def scoped():
        t.check()
        tabs=[e for e in s.elements if e['role']=='TabItem' and e.get('selected') and t.marker in str(e)]
        if len(tabs)!=1:
            raise RuntimeError('wrong tab')
        return tabs[0]
    scoped()
    body=s.find(role='Document')
    if body.get('value')!='AstrionProbe417':
        raise RuntimeError('wrong document')
    s.act('set_value',body,value=expected,auto=False)
    s.read(timeout_ms=4000)
    scoped()
    checks['text_exact']=s.find(role='Document').get('value')==expected
    if checks['text_exact']:
        s.act('click',s.find(automation_id='File'),button='left',count=1,auto=False)
        s.read(timeout_ms=4000)
        scoped()
        options=[e for e in s.elements if e.get('role')=='MenuItem' and e.get('label') in ('保存','Save')]
        checks['save_found']=len(options)==1
        if len(options)==1:
            s.act('click',options[0],button='left',count=1,auto=False)
        else:
            if s.find(automation_id='File').get('expanded'):
                s.act('click',s.find(automation_id='File'),button='left',count=1,auto=False)
        checks['file_exact']=bool(wait_for(lambda:t.file.read_text(encoding='utf-8-sig')==expected,1.2))
        s.read(timeout_ms=4000)
    tab=scoped()
    if checks.get('file_exact') or s.find(role='Document').get('value')=='AstrionProbe417':
        close=s.find(automation_id='CloseButton',parent_index=tab['element_index'])
        s.act('click',close,button='left',count=1,auto=False)
        checks['test_tab_closed']=bool(wait_for(lambda:not t.valid(),1.5))
    else:
        # Leave the isolated test file available if Windows denied the save.
        checks['test_tab_closed']=False


if __name__=='__main__':
    run('notepad',editor)
