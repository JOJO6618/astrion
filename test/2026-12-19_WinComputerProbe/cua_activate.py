"""Use Cua's own activation command before the foreground guard in the same fixture."""
import cua_electron as app
from cua_test import Test,Path,tempfile,json,HERE,os,time


class ActivateTest(Test):
    def act(self,op,items,**kwargs):
        if op=='click':
            self.call('bring_to_front')
            time.sleep(.3)
            return
        super().act(op,items,**kwargs)


if __name__=='__main__':
    app.Test=ActivateTest
    os.environ['CUA_PROBE_FOREGROUND']='1'
    results=[]
    for _ in range(3):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            results.append(app.run(Path(folder)))
    (HERE/'cua-activate.json').write_text(json.dumps(results,indent=2)+'\n',encoding='utf8')
    for r in results:
        print(r.get('skipped'),r.get('typed_exact'),[item for item in r['calls'] if item.get('op')!='get_window_state'])
