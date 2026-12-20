import base64
import json
import struct
import time
import exercise as e


def test(key):
    r=m.call('get_window_state',{**w,'session':e.SESSION,'include_screenshot':True,'screenshot_format':'png','tree_format':'elements'})
    data=r['structuredContent']
    img=next(base64.b64decode(i['data']) for i in r['content'] if i['type']=='image')
    sz=struct.unpack('>II',img[16:24]);b=e.windows(p['pid'])[0]['bounds']
    a=next(i['frame'] for i in data['elements'] if i.get('label')=='Increment')
    x=(a['x']+a['w']/2-b['x'])*sz[0]/b['width'];y=(a['y']+a['h']/2-b['y'])*sz[1]/b['height']
    old=e.state(f)['count'];e.call('click',**w,x=x,y=y,delivery_mode='background');time.sleep(.2)
    e.record(key,[b,sz,[x,y],e.state(f)['count']-old])


with e.MCP('cua') as m,e.Channel([str(e.FIXTURE)]) as f:
    e.driver=m;m.discover();p=f.receive();time.sleep(.3);w=dict(pid=p['pid'],window_id=p['window']);orig=e.windows(p['pid'])[0]['bounds']
    e.record('before',e.native('inventory')['screens']);test('retina_main')
    with e.Channel([str(e.ROOT/'Retina')]) as v:
        d=v.receive();e.record('display',d);e.record('screens',e.native('inventory')['screens'])
        if d['id'] in set(e.OUT['screens'])-set(e.OUT['before']) and d['w']>=800:
            try:
                e.call('set_window_frame',**w,x=d['x']+65,y=d['y']+80,width=360,height=218);time.sleep(.5);test('retina_virtual');v.send('');e.record('settled',v.receive())
            finally:e.call('set_window_frame',**w,**orig)
    f.send('quit');e.call('end_session')
time.sleep(.7);e.record('after',e.native('inventory')['screens']);(e.HERE/'retina.json').write_text(json.dumps(e.OUT,indent=2)+'\n')
