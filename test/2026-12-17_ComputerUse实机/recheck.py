"""Only the freshly started test apps and temporary extension displays."""
import json
import time
import exercise as e


def calc():
    w=e.open_clean(e.CALC)
    try:
        for key in ['全部清除','2','加','3','等于']:
            rows=e.tree(w)['elements']
            match=[r for r in rows if r['role']=='AXButton' and r.get('label') in (key,'清除' if key=='全部清除' else key)]
            if len(match)!=1: raise RuntimeError('missing button '+key)
            e.call('click',element_token=match[0]['element_token'],delivery_mode='background')
        time.sleep(.4)
        t=e.tree(w);obs=t.get('observations',[])
        e.record('display_rows',len(obs));e.record('calc_2_plus_3', any('5' in str(o.get('value','')) or '5' in str(o.get('label','')) for o in obs))
        e.record('calc_text_roles',list({x.get('role','') for x in obs}))
    finally:
        if e.native('inventory')['running'][e.CALC]==[w['pid']] and [i['window_id'] for i in e.windows(w['pid'])]==[w['window_id']]:
            e.call('hotkey',**w,keys=['cmd','q'],delivery_mode='background'); time.sleep(.6)


def board_and_text():
    w=e.open_clean(e.ED);pid=w['pid'];time.sleep(.4)
    try:
        if e.native('info',pid).get('refused'):return
        e.native('select',pid)
        with e.Channel([str(e.ROOT/'Board')]) as board:
            if board.receive()['ready']:
                try:
                    marker='ASTRION_CU_ONLY_417'
                    e.record('clipboard_write',bool(e.call('clipboard_write',text=marker)))
                    ok=marker in str(e.call('clipboard_read',include_text=True)); e.record('clipboard_read',ok)
                    if ok:
                        e.call('hotkey',**w,keys=['cmd','v'],delivery_mode='background');time.sleep(.3)
                        e.record('paste',e.native('info',pid).get('hasPaste'))
                finally:
                    board.send('restore');e.record('board_restored',board.receive())
    finally:
        if not e.native('info',pid).get('refused'):
            e.call('hotkey',**w,keys=['cmd','s'],delivery_mode='background');time.sleep(.55)
            e.record('paste_on_disk','ASTRION_CU_ONLY_417' in e.DOC.read_text(encoding='utf8'))
            e.native('quit',pid);time.sleep(.7)


def displays():
    with e.Channel([str(e.FIXTURE)]) as f:
        p=f.receive();time.sleep(.35);w=dict(pid=p['pid'],window_id=p['window']);original=e.windows(w['pid'])[0]['bounds']
        for i,(ww,hh) in enumerate([(1440,900),(1600,900),(1280,800)]):
            d=e.call('agent_display',action='create',width=ww,height=hh,name='Astrion Trial '+str(i));time.sleep(.9)
            if 'display_id' not in d: continue
            try:
                l=e.call('agent_display',action='list');e.record('display'+str(i),[[ww,hh],d,l])
                r=l['displays'][0];e.call('set_window_frame',**w,x=r['x']+70,y=r['y']+55,width=480,height=300)
                time.sleep(.3);e.record('bounds'+str(i),e.windows(w['pid'])[0]['bounds'])
                if i==1:
                    e.record('other_session_list',e.driver.call('agent_display',{'action':'list','session':'astrion-lab-other'}).get('structuredContent'))
                    e.record('other_session_remove_denied',e.driver.call('agent_display',{'action':'remove','session':'astrion-lab-other','display_id':d['display_id']}).get('isError',False))
            finally:
                if i==2:e.call('end_session')
                elif d['display_id'] in e.native('inventory')['screens']:e.release(d)
                time.sleep(.7);e.record('returned'+str(i),e.windows(w['pid'])[0]['bounds']==original)
        f.send('quit')


if __name__=='__main__':
    e.record('before',e.native('inventory'))
    with e.MCP('cua') as m:
        e.driver=m;m.discover();e.call('start_session')
        for fun in (calc,board_and_text,displays):
            try:fun()
            except Exception as exc:e.record('failed.'+fun.__name__,str(exc)[:160])
        e.call('end_session')
    time.sleep(.4);e.record('after',e.native('inventory'))
    (e.HERE/'second.json').write_text(json.dumps(e.OUT,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
