"""Find brightness changes surrounding the plus, excluding the glyph and capsule edge."""
from pathlib import Path
import subprocess
import sys
import numpy as np
from PIL import Image, ImageDraw


def measure(path: Path, y: int = 770) -> None:
    output = subprocess.check_output(['ffprobe', '-v', 'error', '-select_streams', 'v:0', '-show_entries',
                                      'frame=best_effort_timestamp_time', '-of', 'csv=p=0', path])
    times = [float(t.split(b',')[0]) for t in output.splitlines() if t.strip()]
    raw = subprocess.check_output(['ffmpeg', '-loglevel', 'error', '-i', path, '-vf',
                                   f'crop=276:144:60:{y * 3 - 72}', '-fps_mode', 'passthrough',
                                   '-enc_time_base', '1:60000', '-pix_fmt', 'gray', '-f', 'rawvideo', '-'])
    images = np.frombuffer(raw, dtype=np.uint8).reshape(-1, 144, 276)
    assert len(times) == len(images)
    dy, dx = np.indices((144, 276)) - 71.5
    radial = np.hypot(dy, dx) / 3
    inner = (radial > 10) & (radial < 16)
    edge = (radial >= 16) & (radial <= 18.5)
    center = radial < 8
    values = images[:, :, 170:214][:, 44:100].mean((1, 2))
    # Require both strokes of the plus rather than a single dark pixel (e.g. the file icon).
    strokes = center & ((abs(dx) < 1.5) | (abs(dy) < 1.5))
    visible = (images[:, strokes].mean(1) < 120) & (values > 226)
    signal = values - images[:, inner].mean(1)
    border = values - images[:, edge].mean(1)
    print('time,background,interior contrast,edge contrast,plus visible')
    lines = [f'{t:.4f},{v:.2f},{s:.2f},{e:.2f},{int(b)}' for t,v,s,e,b in zip(times,values,signal,border,visible)]
    path.with_suffix('.csv').write_text('\n'.join(lines) + '\n')
    chosen = []
    for sec in range(int(times[-1]) + 1):
        pool = [i for i,t in enumerate(times) if int(t) == sec and visible[i]]
        if not pool:
            continue
        i = max(pool, key=lambda j: max(signal[j], border[j]))
        print(lines[i])
        chosen.append(i)
    canvas = Image.new('L', (8 * 150, 164 * max(1, (len(chosen) + 7) // 8)), 224)
    draw = ImageDraw.Draw(canvas)
    for j,i in enumerate(chosen):
        left,top = j%8*150, j//8*164
        canvas.paste(Image.fromarray(images[i,:,:150]), (left, top))
        draw.text((left+2,top+145), f'{times[i]:.2f}s  {signal[i]:.1f}/{border[i]:.1f}', fill=40)
    canvas.save(path.with_suffix('.png'))


if __name__ == '__main__':
    measure(Path(sys.argv[1]))
