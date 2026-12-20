"""Opt-in macOS product regression. Only the two local synthetic apps are controlled."""
import argparse
import json
from pathlib import Path
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-18_后台菜单并发'))
from batch import ready  # noqa: E402
from targets import Channel, OUT, Row, ask, check, fixture, inventory, report  # noqa: E402

CASES = ('plain.ax', 'pull.ax', 'pull.point', 'toolbar.point', 'nested.point',
         'toolbar.ax', 'nested.ax', 'bar.ax', 'bar.invoke', 'editor.right',
         'popup.ax', 'recreate')


def request(product: Channel, op: str, **args: object) -> Row:
    product.send(json.dumps(dict(op=op, **args)))
    result = product.receive(timeout=26)
    if 'error' in result:
        raise RuntimeError(f"{op} {result['error']} {result.get('at', '')}")
    return result


def sample(product: Channel, peer: Channel, window: Row, case: str) -> Row:
    check(window['pid'] == peer.proc.pid and window['id'] > 0 and not window['front'],
          'invalid_fixture')
    prepared = request(product, 'prepare', pid=window['pid'], window=window['id'], case=case)
    check(prepared['ready'], 'invalid_target')
    ready()
    with fixture('sentinel') as (front, pad):
        ask(front, 'ownFront')
        time.sleep(.32)
        check(ask(front)['key'], 'sentinel_not_key')
        ids = [str(pad['pid']), str(window['pid'])]
        with (Channel([str(OUT / 'Monitor'), *ids, str(window['id'])]) as monitor,
              Channel([str(OUT / 'KeySample'), *ids]) as timer):
            check(monitor.receive()['key'] and timer.receive()['key'], 'invalid_initial_owner')
            time.sleep(.12)
            check(ask(front, 'reset')['front'] and ask(monitor, 'reset')['key']
                  and ask(timer, 'reset')['key'], 'focus_changed')
            status = ask(front)
            check(status['front'] and status['key'] and not status['pointerMoved'], 'operator_input')
            check(not ask(peer)['opens'], 'already_open')
            action = request(product, 'act', frontPid=pad['pid'], frontWindow=pad['window'])
            time.sleep(.22)
            state = ask(peer)
            view = ask(monitor)
            timing = ask(timer)
            control = ask(front)
            if state['depth']:
                ask(peer, 'cancel')  # Local NSMenu.cancelTracking, no global events.
            return dict(case=case, **action, hits=state['hits'], opens=state['opens'],
                        depth=state['depth'], layers=view['layers'], key=view['key'],
                        us=view['us'], timing=timing, front=control['front'],
                        switched=control['frontChanges'], moved=control['pointerMoved'])


def verify(row: Row) -> None:
    check(row['front'] and not row['switched'] and not row['moved'], 'operator_input')
    check(row['key'] and row['timing']['key'], 'focus_not_restored')
    check(row.get('bound') and row.get('focus'), 'binding_missing')
    check(row.get('reason') != 'user_busy', 'operator_busy')
    if row.get('reobserve'):
        check(not row['success'] and row['dispatch'] == 'dispatched_unverified'
              and not row['refs'] and not row['captures'] and not row['capture'], 'stale_refs')
    elif row.get('reason', '').endswith('_would_raise_window'):
        check(not row['success'] and row['dispatch'] == 'not_dispatched' and not row['opens']
              and not row['hits'] and not row['layers'], 'preflight_mismatch')
    else:
        check(row['success'], 'unexpected_refusal')
    if row['case'] in ('plain.ax', 'bar.invoke'):
        check(row['hits'] == 1, 'missing_or_duplicate_command')
    elif row['case'] == 'popup.ax':
        check(row.get('reason') == 'popup_menu_would_raise_window', 'expected_popup_refusal')
    elif row['case'] == 'editor.right' and not row['opens']:
        check(row.get('reason') == 'context_menu_would_raise_window', 'expected_context_refusal')
    else:
        check(row['opens'] > 0 and row['focus'] == 'released', 'missing_menu_or_release')


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--resources', type=Path)
    parser.add_argument('cases', nargs='+', choices=CASES)
    options = parser.parse_args()
    command = ['node', str(HERE / 'product.mjs')]
    if options.resources:
        command.append(str(options.resources.resolve()))
    ready()
    before = inventory()
    screens = {s['id'] for s in before['screens']}
    initial = next(a['instance'] for a in before['apps'] if a['front'])
    with Channel(command) as product:
        try:
            screen = product.receive(timeout=22)['screen']
            check(screen not in screens, 'not_new_screen')
            for case in options.cases:
                time.sleep(.8)
                ready()
                if case == 'recreate':
                    changed = request(product, 'recreate')
                    screen = changed['screen']
                    check(screen not in screens and changed['changed'], 'identity_reused')
                    report(recreated=True, same_driver=True)
                    continue
                with Channel([str(OUT / 'Matrix.app/Contents/MacOS/Matrix'), str(screen), case]) as peer:
                    try:
                        row = sample(product, peer, peer.receive(), case)
                        report(**row)
                        verify(row)
                    finally:
                        if peer.proc.poll() is None:
                            peer.send('quit')
                check(peer.proc.returncode == 0, 'fixture_shutdown_failed')
        finally:
            if product.proc.poll() is None:
                product.send('{"op":"quit"}')
                product.proc.stdin.close()
            check(product.proc.wait(timeout=10) == 0, 'product_shutdown_failed')
    time.sleep(.5)
    after = inventory()
    check(screens == {s['id'] for s in after['screens']}, 'display_changed')
    check(any(a['front'] and a['instance'] == initial for a in after['apps']), 'front_changed')
    report(cleanup=True, original_front=True, displays_restored=True)


if __name__ == '__main__':
    main()
