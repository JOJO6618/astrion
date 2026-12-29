"""Build an offline, frame-steppable review from local synthetic Flutter captures."""
import argparse
import base64
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ui', type=Path)
    parser.add_argument('media', type=Path)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    motion = json.loads((args.ui / 'metrics.json').read_text())
    attachments = json.loads((args.media / 'comparison.json').read_text())
    groups = []
    for kind, caption, key, start in [
        ('ui', '发送气泡', 'send', None), ('ui', '气泡落点', 'sent', None),
        ('ui', '输入栏展开', 'focus', None), ('ui', '输入首行', 'line', None),
        ('ui', '一行转两行', 'wrap', None), ('ui', '两行转三行', 'morelines', None),
        ('ui', '缩回单行', 'shrink', None), ('ui', '流式回复', 'stream', None),
        ('ui', '停止生成', 'stop', None), ('ui', '侧栏展开', 'sidebar', None),
        ('ui', '切换更多页', 'explore', None), ('media', '打开附件', 'menu', 51.9333),
        ('media', '展开相册', 'photos', 55.3667), ('media', '相册返回', 'back', None),
        ('media', '收回相册', 'collapse', 57.0),
        ('media', '打开相机', 'camera', None), ('media', '相机返回', 'return', 65.8667),
        ('media', '收回菜单', 'dismiss', 52.8333),
    ]:
        if kind == 'ui':
            samples = motion.get(key, {}).get('data', [])
            folder = args.ui
        else:
            samples = []
            folder = args.media
            data = attachments.get(key, {})
            for i, (top, delta) in enumerate(zip(data.get('referenceTop', []), data.get('signedErrorPx', []))):
                samples.append({'s': round(start + i / 30, 4), 'ref': [top],
                                'render': [top + delta], 'error': [delta]})
        files = sorted(folder.glob(f'{key}_[0-9][0-9].png'))
        if not files:
            files = [folder / f'{key}.png']
        groups.append({'name': caption, 'key': key, 'samples': samples, 'images': [
            base64.b64encode(file.read_bytes()).decode('ascii') for file in files
        ]})
    stills = {
        'home': '新对话', 'multiline': '三行输入', 'typed': '待发送', 'reply': '回复结束',
        'history': '长对话', 'search': '本机搜索', 'explore': '更多', 'menu': '对话菜单',
        'approval': '设备审批', 'asta': 'Asta', 'compact_false': '深色输入', 'dark_false': '深色回复',
        'compact_true': '窄屏输入 · 472 × 872', 'dark_true': '窄屏回复 · 472 × 872',
    }
    groups.append({'name': '界面样例', 'key': 'stills', 'labels': list(stills.values()),
                   'samples': [], 'images': [
                       base64.b64encode((args.ui / f'{name}.png').read_bytes()).decode('ascii')
                       for name in stills
                   ]})
    page = Path(__file__).with_name('review.html').read_text(encoding='utf-8')
    args.report.write_text(page.replace('/*data*/[]', json.dumps(groups, ensure_ascii=False)), encoding='utf-8')


if __name__ == '__main__':
    main()
