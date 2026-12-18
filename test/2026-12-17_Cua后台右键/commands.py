"""Cua-only item selection and an independent menu bar control. Use only the test RTF."""
import argparse
import os
import time

from paired import (Channel, Driver, LAB, ask, check, close_ui, control, display, document,
                    left, metrics, placed, probe, report, system_click)


def run(context: bool) -> None:
    original = document()
    with display(True) as s:
        os.environ['CUA_LAB_CONTEXT_DISPLAY'] = f"{s['id']}:{s['serial']}"
        with Driver('early' if context else 'official') as d, placed(d, s, original) as w:
            state = probe(w, 'select')
            check(state.get('selected'), 'selection_not_confirmed')
            tree = d.tree(w, True)
            area, = [e for e in tree['elements'] if e['role'] == 'AXTextArea'
                     and 'Astrion MenuLab 417' in e.get('value', '')]
            with control(w) as (front, watch), Channel([str(LAB / 'FocusMeter'),
                     str(front.proc.pid), str(w['pid'])]) as key:
                check(key.receive()['okNow'], 'initial_focus')
                panel = ask(front)
                if not context:
                    check(system_click(panel, 'place') == 0, 'test_pad_position')
                    time.sleep(0.72)
                    check(left(front, panel) == (0, 1), 'initial_click')
                    time.sleep(0.55)
                hits, click, dialog, count = [], None, {}, None
                check(ask(front, 'reset')['key'] and ask(key, 'reset')['okNow'], 'focus_changed')
                ask(watch, 'reset')
                try:
                    if context:
                        d.right(w, tree, area, 'pixel', tuple(state['point']))
                        check(probe(w)['fonts'] == 1, 'font_not_on_menu')
                        items = [e for e in d.tree(w)['elements'] if e['role'] == 'AXMenuItem']
                        count = len(items)
                        hits = [e['element_token'] for e in items if e.get('element_token') and
                                '字体...' in (e.get('label'), e.get('title'), e.get('name'))]
                        check(len(hits) == 1 and ask(front)['front'], 'no_exact_match')
                        result = d.call('click', dict(element_token=hits[0], delivery_mode='background',
                                                     post_action_wait='none'))
                    else:
                        check(probe(w)['windows'] == 1 and ask(front)['front'], 'unexpected_ui')
                        result = d.call('invoke_menu', dict(pid=w['pid'], window_id=w['id'],
                                        path=['格式', '字体...'], delivery_mode='background'))
                    for _ in range(8):
                        time.sleep(0.19)
                        dialog = probe(w)
                        if dialog.get('fontDialog') or result.get('isError'):
                            break
                    if not context and dialog.get('fontDialog') and ask(front)['front']:
                        click = left(front, panel)
                finally:
                    end = close_ui(w)
                    time.sleep(0.25)
                stats = metrics(front, watch)
                stats['sent'] = int(click is not None and click[0] == 0)
                report(context=context, menu_items=count, matches=len(hits),
                       code=result.get('structuredContent', {}).get('code'),
                       dialog=dialog.get('fontDialog', False), click=click, selected=end.get('selected'),
                       closed=end['windows'] == 1 and not end['menuWindows'], key_final=ask(key), **stats)
    check(document()['bounds'] == original['bounds'], 'restore_failed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('source', choices=['context', 'bar'])
    run(parser.parse_args().source == 'context')
