"""Contact sheets using presentation time, including periods without a new frame."""
import subprocess
import sys
from pathlib import Path
from PIL import Image, ImageDraw


def sheet(video: Path, fps: int, x: int, y: int, width: int, height: int, scale: int, count: int) -> None:
    size = width // scale, height // scale
    raw = subprocess.check_output([
        'ffmpeg', '-loglevel', 'error', '-i', video, '-vf',
        f'fps={fps},crop={width}:{height}:{x}:{y},scale={size[0]}:{size[1]}',
        '-pix_fmt', 'rgb24', '-f', 'rawvideo', '-'])
    stride = size[0] * size[1] * 3
    rows = (len(raw) // stride + count - 1) // count
    canvas = Image.new('RGB', (count * size[0], rows * (size[1] + 14)), '#efefef')
    draw = ImageDraw.Draw(canvas)
    for i in range(len(raw) // stride):
        left, top = i % count * size[0], i // count * (size[1] + 14)
        image = Image.frombytes('RGB', size, raw[i * stride:(i + 1) * stride])
        canvas.paste(image, (left, top))
        draw.text((left + 2, top + size[1]), f'{i / fps:.2f}', fill='#313131')
    canvas.save(video.with_name(f'{video.stem}-{fps}-{y}.png'))


if __name__ == '__main__':
    sheet(Path(sys.argv[1]), *map(int, sys.argv[2:]))
