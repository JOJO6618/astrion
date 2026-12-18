"""Resolve remaining ambiguities without replacing the user's promised clipboard data."""
import json
import subprocess
import time
import exercise as e


def cycle():
    with e.Channel([str(e.FIXTURE)]) as f:
        p=f.receive();time.sleep(.3); w=dict(pid=p['pid'],window_id=p['window'])
        before=e.windows(w['pid'])[0]['bounds']
        for i in range(3):
            session=e.SESSION+str(i)
            with e.MCP('cua') as m:
                m.discover()
                def ask(tool,**args):
                    res=m.call(tool,dict(session=session,**args))
                    return res.get('structuredContent',{})
                ask('start_session')
                d=ask('agent_display',action='create',width=1280,height=800,name='Astrion Exit Lab')
                assert d['display_id'] not in start['screens'];time.sleep(.4)
                ask('set_window_frame',**w,x=d['x']+95,y=d['y']+65,width=440,height=310)
                time.sleep(.25)
                if i==0:ask('end_session')
                elif i==1:
                    foreign=m.call('agent_display',dict(action='remove',display_id=d['display_id'],session=session+'Other'))
                    e.record('foreign_response',str(foreign.get('structuredContent',{}))[:220])
                else:m.proc.kill();m.proc.wait(timeout=4)
                time.sleep(.8)
                e.record('release_'+str(i),{'display_gone':d['display_id'] not in e.native('inventory')['screens'],'frame_restored':e.windows(w['pid'])[0]['bounds']==before})
            if e.windows(w['pid'])[0]['bounds']!=before:e.call('set_window_frame',**w,**before)
        f.send('quit')


def isolated():
    result=subprocess.check_output([str(e.ROOT/'PrivateBoard')],text=True,timeout=5)
    e.record('private_board',json.loads(result))
    w=e.open_clean(e.ED);pid=w['pid'];time.sleep(.4)
    try:
        if e.native('info',pid).get('refused'):return
        def measure():return json.loads(subprocess.check_output([str(e.ROOT/'PrivateBoard'),str(pid)],text=True,timeout=5))
        e.native('select',pid);e.record('selection_before',measure())
        e.call('press_key',key='right',**w,delivery_mode='background');time.sleep(.18);e.record('arrow',measure())
        e.call('invoke_menu',path=['编辑','全选'],**w,delivery_mode='background');time.sleep(.2);e.record('select_all',measure())
        e.native('select',pid);t=e.tree(w,True)
        e.call('drag',**w,from_x=40,from_y=104,to_x=255,to_y=104,duration_ms=280,delivery_mode='background');time.sleep(.45);e.record('drag',measure())
        e.call('scroll',direction='down',amount=8,x=200,y=230,**w,delivery_mode='background');time.sleep(.6);e.record('scroll',measure())
    finally:
        e.native('quit',pid);time.sleep(.65)


start=e.record('before',e.native('inventory'))
with e.MCP('cua') as driver:
    e.driver=driver;driver.discover();e.call('start_session')
    for case in (cycle,):
        try:case()
        except Exception as err:e.record('failed.'+case.__name__,str(err)[:150])
    types=e.call('clipboard_read',include_text=False);e.record('general_types_only',bool(types))
    e.call('end_session')
time.sleep(.4);e.record('after',e.native('inventory'))
(e.HERE/'recovery.json').write_text(json.dumps(e.OUT,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
