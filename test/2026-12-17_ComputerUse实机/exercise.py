"""Host-only lab. No global screenshots, app census, or writes to existing windows."""
import collections
import json
import os
from pathlib import Path
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-16_ComputerUse驱动对测'))
from transport import Channel, FIXTURE, MCP, ROOT, text
from observe import state

LAB = str(ROOT / 'Lab')
DOC = ROOT / 'AstrionBench417.txt'
ED = 'com.apple.TextEdit'
CALC = 'com.apple.calculator'
SESSION = 'astrion-test-' + str(os.getpid())
OUT = {}


def native(*args):
    return json.loads(subprocess.check_output([LAB, *map(str, args)], timeout=8))


def record(key, result):
    OUT[key] = result
    print(key, str(result)[:420], flush=True)
    return result


def call(tool, **args):
    res = driver.call(tool, dict(session=SESSION, **args))
    data = res.get('structuredContent') or {}
    if res.get('isError') or data.get('refusal'):
        record('error.' + tool, text(res)[:240] if 'clipboard' not in tool else 'refused')
        return {}
    if tool == 'get_window_state':
        data['image_bytes'] = sum(len(x.get('data', ''))*3//4 for x in res['content'] if x['type']=='image')
    return data or {'message':text(res)[:240]}


def windows(pid):
    return [w for w in call('list_windows',pid=pid).get('windows',[]) if w['pid']==pid and w.get('layer')==0 and w.get('bounds',{}).get('width',0)>100]


def tree(w, screen=False):
    return call('get_window_state', **w, include_accessibility_tree=True,include_screenshot=screen,tree_format='elements')


def token(w,label):
    return next(e['element_token'] for e in tree(w)['elements'] if e.get('label')==label)


def open_clean(bundle):
    before=native('inventory')['running'][bundle]
    if before:
        raise RuntimeError('refusing existing instance')
    args={'bundle_id':bundle,'creates_new_application_instance':True}
    if bundle==ED:
        args['urls']=[str(DOC)]
    reply=call('launch_app',**args)
    record('launch.'+bundle, {k: v for k,v in reply.items() if k in ('pid','bundle_id','launched','app_name')})
    for _ in range(18):
        time.sleep(.22)
        ids=native('inventory')['running'][bundle]
        if len(ids)!=1 or ids[0] in before: continue
        pid=ids[0]
        if reply.get('pid',pid)!=pid: continue
        rows=windows(pid)
        if len(rows)!=1 or (bundle==ED and DOC.stem not in rows[0]['title']): continue
        return dict(pid=pid,window_id=rows[0]['window_id'])
    raise RuntimeError('no new isolated window')


def release(d):
    return call('agent_display',action='remove',display_id=d['display_id'])


def fixture():
    with Channel([str(FIXTURE)]) as f:
        f.receive();time.sleep(.25);p=state(f);w=dict(pid=p['pid'],window_id=p['window'])
        frame=windows(p['pid'])[0]['bounds'];record('connect',w)
        t=tree(w,True);record('snapshot',[len(t.get('elements',[])),t['image_bytes']]);record('find',bool(token(w,'Increment')))
        record('wait_for',str(call('verify_state',**w,expect=[{'window':{'exists':True}}],timeout_ms=550))[:190])
        record('cursor_before',call('get_cursor_position'))
        d=call('agent_display',action='create',name='Astrion Test A',width=1440,height=900)
        if 'display_id' not in d: return
        record('display_a',d)
        try:
            time.sleep(.35)
            loc=dict(x=d['x']+80,y=d['y']+70,width=360,height=218)
            call('set_window_frame',**w,**loc); time.sleep(.25)
            record('on_virtual', windows(p['pid'])[0]['bounds']);record('virtual_screenshot',tree(w,True)['image_bytes'])
            with Channel([LAB,'stream',str(d['display_id']),str(p['window']),str(p['pid'])]) as sc:
                if sc.receive().get('ready'):
                    for _ in range(12):
                        state(f,'increment');time.sleep(.13)
                    record('dual_stream',sc.receive())
            bg=dict(delivery_mode='background',post_action_wait='none')
            call('click',element_token=token(w,'Increment'),**bg);time.sleep(.12);record('click_count',state(f)['count'])
            call('click',action='press',element_token=token(w,'Flag'),**bg);time.sleep(.12);record('perform_action',state(f)['checked'])
            call('set_value',element_token=token(w,'ProbeText'),value='Astrion',post_action_wait='none');time.sleep(.15)
            record('set_value',any(e.get('value')=='Astrion' for e in tree(w)['elements']))
            record('move_pointer',call('move_cursor',target={'kind':'window',**w},x=70,y=172))
            record('cursor_after',call('get_cursor_position'))
            record('drag',call('drag',**w,**bg,from_x=30,from_y=119,to_x=64,to_y=119,duration_ms=150))
            steps=[{'tool':'click','args':{'role':'AXButton','name':'Increment'}} for _ in range(3)]
            result=call('run_steps',**w,steps=steps,delivery_mode='background',foreground_fallback=False)
            record('steps',[result.get('ok'),state(f)['count'],str(result)[:160]])
            script='const app=await cua.getApp({pid:%s,windowId:%s});for(let i=0;i<2;i++){await app.click({role:"AXButton",name:"Increment"})}return (await app.query({role:"AXButton"})).length;'%(w['pid'],w['window_id'])
            result=call('run_script',script=script,timeout_ms=4500,max_calls=12)
            record('script',[state(f)['count'],str(result)[:180]])
            record('fg_click',call('click',**w,delivery_mode='foreground',element_token=token(w,'Increment'),post_action_wait='none'))
            time.sleep(.25);record('fixture_final',state(f))
            d2=call('agent_display',action='create',name='Astrion Test B',width=1024,height=768)
            if 'display_id' in d2:
                record('display_b',d2);time.sleep(.3)
                record('two_screens',native('inventory')['screens'])
                release(d2);time.sleep(.3)
            record('parked',str(call('agent_display',action='list'))[:350])
        finally:
            release(d);time.sleep(.6)
            current=windows(p['pid'])[0]['bounds'];record('auto_return',[frame,current,current==frame]);f.send('quit')


def textedit():
    w=open_clean(ED);pid=w['pid'];time.sleep(.35)
    try:
        info=native('info',pid);record('editor_initial',info)
        if info.get('refused'): return
        t=tree(w,True);es=t.get('elements',[]);record('editor_tree',dict(collections.Counter(e['role'] for e in es)));record('editor_shot',t['image_bytes'])
        old=windows(pid)[0]['bounds'];d=call('agent_display',action='create',name='Astrion Text Lab',width=1920,height=1080)
        try:
            if 'display_id' not in d: return
            record('text_display',d);time.sleep(.5)
            call('set_window_frame',**w,x=d['x']+120,y=d['y']+70,width=720,height=480);time.sleep(.22)
            record('editor_virtual',windows(pid)[0]['bounds']);record('editor_dock_policy',native('info',pid).get('dock'))
            record('select_text',native('select',pid))
            with Channel([LAB,'board']) as board:
                if board.receive().get('ready'):
                    try:
                        marker='ASTRION_CU_ONLY_417'; r=call('clipboard_write',text=marker);record('clipboard_write',bool(r))
                        r=call('clipboard_read',include_text=True);record('clipboard_read',marker in str(r))
                        if marker in str(r):
                            call('hotkey',**w,keys=['cmd','v'],delivery_mode='background');time.sleep(.3);record('paste',native('info',pid).get('hasPaste'))
                    finally:
                        board.send('restore');record('clipboard_restore',board.receive())
            call('press_key',**w,key='right',delivery_mode='background');time.sleep(.16)
            call('type_text',**w,text='星河实验',delivery_mode='background');time.sleep(.35);record('editor_type',native('info',pid))
            record('editor_scroll',call('scroll',**w,direction='down',amount=4,by='page',delivery_mode='background'))
            record('editor_drag',call('drag',**w,from_x=30,from_y=53,to_x=180,to_y=53,duration_ms=250,delivery_mode='background'))
            menu=['编辑','全选'] if '编辑' in info.get('menu',[]) else ['Edit','Select All']
            record('editor_menu',call('invoke_menu',**w,path=menu,delivery_mode='background'))
            record('editor_min',native('min',pid));time.sleep(.38);record('editor_mini',native('info',pid).get('minimized'))
            record('editor_restore',native('restore',pid));time.sleep(.44)
            call('set_window_frame',**w,**old);time.sleep(.25);record('manual_return',windows(pid)[0]['bounds']==old)
        finally:
            if 'display_id' in d: release(d);time.sleep(.55)
        record('return_after_remove',windows(pid)[0]['bounds']==old)
    finally:
        if not native('info',pid).get('refused'):
            call('hotkey',**w,keys=['cmd','s'],delivery_mode='background');time.sleep(.55)
            record('saved_to_synthetic_file','星河实验' in DOC.read_text('utf8',errors='replace'))
            record('quit_app',native('quit',pid));time.sleep(.7);record('quit_verified',pid not in native('inventory')['running'][ED])


def calculator():
    w=open_clean(CALC);time.sleep(.35)
    try:
        t=tree(w,False);es=t.get('elements',[])
        record('calc_tree',dict(collections.Counter(e['role'] for e in es)))
        record('calc_buttons',[e.get('label','') for e in es if e['role']=='AXButton'][:32])
        for x in ['2','+','3','=']:
            es=tree(w)['elements'];match=[e for e in es if e['role']=='AXButton' and x in (e.get('label'),e.get('title'),e.get('description'))]
            if len(match)==1:call('click',element_token=match[0]['element_token'],delivery_mode='background')
            else:call('press_key',**w,key={'=':'return'}.get(x,x),delivery_mode='background')
        time.sleep(.3);record('calc_result_5',any(str(e.get(k))=='5' for e in tree(w)['elements'] if e['role']!='AXButton' for k in ('label','value','title')))
    finally:
        if native('inventory')['running'][CALC]==[w['pid']] and [item['window_id'] for item in windows(w['pid'])]==[w['window_id']]:
            call('hotkey',**w,keys=['cmd','q'],delivery_mode='background');time.sleep(.6)
            record('calc_quit',w['pid'] not in native('inventory')['running'][CALC])


def own_force():
    # No user data, only our dedicated fixture. Cua must deny a foreign process.
    with Channel([str(FIXTURE)]) as f:
        p=f.receive();assert p['pid']==f.proc.pid
        record('foreign_kill_denied',not bool(call('kill_app',pid=p['pid'])) and f.proc.poll() is None)
        if f.proc.poll() is None:
            f.proc.kill();f.proc.wait(timeout=3);record('force_quit_own_fixture',f.proc.returncode==-9)


if __name__=='__main__':
    record('before',native('inventory'))
    if not DOC.exists(): DOC.write_text('Astrion test document\n'+''.join(f'Synthetic line {i}\n' for i in range(180)),encoding='utf8')
    with MCP('cua') as driver:
        driver.discover();call('start_session');call('set_agent_cursor_enabled',enabled=False)
        perms=call('check_permissions',prompt=False);record('status',[perms.get('accessibility'),perms.get('screen_recording')]);assert all(OUT['status'])
        record('list_displays',call('get_screen_size'))
        for case in (fixture,textedit,calculator,own_force):
            try: case()
            except Exception as ex:record('failed.'+case.__name__,str(ex)[:180])
        record('end',call('end_session'))
    time.sleep(.6);record('after',native('inventory'))
    (HERE / (sys.argv[1]+'.json')).write_text(json.dumps(OUT,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
