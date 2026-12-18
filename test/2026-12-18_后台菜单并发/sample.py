"""Real native menu trials. Keep foreground ownership, key routing and menu survival separate."""
import argparse
from collections.abc import Callable
import os
import time

from actions import choose, prepare, send
from targets import (Channel, DRIVERS, Driver, OUT, Row, ask, check, current, display,
                     fixture, inventory, probe, report, system_click, target)


def web_state(w: Row) -> str:
    win = next((v for v in inventory()['windows'] if v['id']==w['id'] and v['pid']==w['pid']), None)
    return next((s for s in ('Ready417','Open417','Select417','Done417') if win and s in win['title']), 'unknown')


def left(front: Channel, pad: Row) -> list[int]:
    before = ask(front)
    if not before['front'] or not before['key'] or before['pointerMoved']:
        return [-1,0]
    rc = system_click(pad,'click')
    time.sleep(.29)
    return [rc,ask(front)['pulse']-before['pulse']]


def compact(peer: Channel | None, w: Row, app: str) -> Row:
    if peer:
        state = ask(peer)
        return {k:v for k,v in state.items() if v and k not in ('pid','id') and not (k=='combo' and v<0)}
    if app == 'word':
        row = probe(w)
        return {k:row[k] for k in ('menus','items','dialogs','menuWindows','windows')}
    return {'page':web_state(w)}


def dismiss(d: Driver, w: Row, app: str, m: Channel) -> None:
    if app == 'native' or not ask(m)['layers']:
        return
    for _ in range(3):
        if app == 'word':
            state = probe(w)
            if state['menus'] == 1 and not state['active'] and state['windows'] == 1:
                probe(w,'cancelMenu')
            elif state['dialogs'] or state['active']:
                break
            else:
                current(w['pid'],w['id'],w['bundle'],w['instance'])
                d.call('press_key',dict(pid=w['pid'],window_id=w['id'],key='escape',delivery_mode='background'))
        else:
            current(w['pid'],w['id'],w['bundle'],w['instance'])
            d.call('press_key',dict(pid=w['pid'],window_id=w['id'],key='escape',delivery_mode='background'))
        time.sleep(.24)
        if not ask(m)['layers']:
            return


def trial(d: Driver, w: Row, peer: Channel | None, app: str, case: str, mode: str,
          cleanup: Callable[[], None] | None = None) -> Row:
    cmd,args,role = prepare(d,w,app,case)
    with fixture('sentinel') as (front,pad):
        ask(front,'ownFront')
        time.sleep(.3)
        check(ask(front)['key'], 'not_key')
        pre = post = concurrent = None
        if mode == 'system':
            check(system_click(pad,'place') == 0,'unsafe_point')
            time.sleep(.65)
            ask(front,'reset')
            pre = left(front,pad)
            if pre != [0,1]:
                return dict(excluded='calibration',pre=pre)
            time.sleep(.52)
        ids = [str(pad['pid']), str(w['pid'])]
        with (Channel([str(OUT/'Monitor'), *ids, str(w['id'])]) as m,
              Channel([str(OUT/'KeySample'), *ids]) as timer):
            check(m.receive()['key'] and timer.receive()['key'], 'bad_initial_owner')
            time.sleep(.12)
            check(ask(front,'reset')['front'] and ask(m,'reset')['key'] and ask(timer,'reset')['key'],
                  'focus_changed')
            before = compact(peer,w,app)
            check(ask(front)['front'] and not ask(front)['pointerMoved'],'operator_input')
            try:
                start = time.monotonic()
                result = send(d,w,cmd,args)
                ms = int((time.monotonic()-start)*1000)
                time.sleep(.21)
                branch = None
                if case.startswith('nested') and 101 in ask(m)['layers']:
                    branch = choose(d,w,'More417')
                    time.sleep(.23)
                opened = compact(peer,w,app)
                mid = ask(m)
                timing = ask(timer)
                # A failed AX press can have opened our fixture's menu before
                # the driver refused a subsequent pixel dispatch.
                visible = peer and opened.get('depth', 0) > 0 and 101 in mid['layers']
                if (mode == 'system' and mid['key'] and timing['key']
                        and (result['effect'] != 'refused' or visible)):
                    concurrent = left(front,pad)
                else:
                    time.sleep(.25)
                after = compact(peer,w,app)
                later = ask(m)
                choice = None
                if mode == 'choose' and ask(front)['front'] and not ask(front)['pointerMoved']:
                    if peer and (later['layers'] or after.get('depth') or after.get('popover') or after.get('sheet')):
                        choice = choose(d,w,'Select417')
                    elif after.get('page') == 'Open417':
                        choice = choose(d,w,'ActionWeb417')
                    time.sleep(.35)
                end = compact(peer,w,app)
                status = ask(front)
                final = ask(m)
            finally:
                dismiss(d,w,app,m)
            # The after-state is already frozen. Close only our synthetic target
            # or the verified lab panel before the empty-pad control click.
            if concurrent is not None and ask(m)['layers']:
                if peer and peer.proc.poll() is None:
                    peer.send('quit')
                    peer.proc.wait(timeout=3)
                elif cleanup:
                    cleanup()
            time.sleep(.24)
            if concurrent is not None and not ask(m)['layers'] and not ask(front)['pointerMoved']:
                post = left(front,pad)
            return dict(role=role,ms=ms,**result,baseline=before,open=opened,after=after,end=end,
                        timing=timing, layers=mid['layers'],remaining=later['layers'],seen=final['seen'],peak=final['peak'],
                        samples=mid['samples'],us=mid['us'],max_gap=mid['gap'],target=mid['target'],
                        unknown=mid['unknown'],other=mid['other'],key_after=mid['key'],total_us=final['us'],
                        lost=status['losses'],switches=status['frontChanges'],moved=status['pointerMoved'],
                        front=status['front'],pre=pre,during=concurrent,post=post,branch=branch,choice=choice)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('version', choices=DRIVERS)
    parser.add_argument('app', choices=['native','word','chrome','electron'])
    parser.add_argument('mode', choices=['idle','system','choose'])
    parser.add_argument('cases',nargs='+')
    parser.add_argument('--physical',action='store_true')
    a = parser.parse_args()
    check(not a.physical or a.app=='native','physical_fixture_only')
    with display(not a.physical) as screen:
        os.environ.pop('CUA_LAB_CONTEXT_DISPLAY',None)
        if not screen['primary']:
            os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{screen['id']}:{screen['serial']}"
        with Driver(a.version) as d:
            for case in a.cases:
                data = dict(version=a.version,app=a.app,case=case,mode=a.mode,physical=a.physical)
                with target(d,screen,a.app,case) as (w,peer):
                    result = trial(d,w,peer,a.app,case,a.mode)
                    report(**data,**result)
                time.sleep(.36)
                if result.get('moved') or result.get('front') is False:
                    break


if __name__ == '__main__':
    main()
