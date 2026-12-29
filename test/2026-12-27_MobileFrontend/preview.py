"""Encode the actual Flutter test frames as a silent, local-only review reel."""
import argparse
from pathlib import Path
import subprocess


def render(ui: Path, media: Path, output: Path) -> None:
    shots: list[Path] = []

    def still(name: str, length: int) -> None:
        shots.extend([ui / f"{name}.png"] * length)

    def sequence(name: str, hold: int = 0, folder: Path = ui) -> None:
        frames = sorted(folder.glob(f"{name}_[0-9][0-9].png"))
        if not frames:
            raise FileNotFoundError(name)
        shots.extend(frames + [frames[-1]] * hold)

    still('home', 20)
    sequence('focus', 10)
    sequence('line', 8)
    sequence('wrap', 11)
    sequence('morelines', 8)
    sequence('shrink')
    still('typed', 14)
    sequence('send')
    still('sent', 12)
    sequence('stream', 8)
    sequence('stop', 14)
    sequence('sidebar', 23)
    still('search', 18)
    sequence('explore', 20)
    still('menu', 21)
    for tag, hold in [('menu', 12), ('photos', 16), ('back', 7),
                      ('camera', 16), ('return', 8), ('dismiss', 6),
                      ('menu', 4), ('photos', 6), ('collapse', 5)]:
        sequence(tag, hold, media)
    still('dark_false', 27)
    if any(not p.is_file() for p in shots):
        raise FileNotFoundError(next(p for p in shots if not p.is_file()))

    command = [
        'ffmpeg', '-nostdin', '-loglevel', 'error', '-n', '-f', 'image2pipe',
        '-framerate', '30', '-vcodec', 'png', '-i', 'pipe:0', '-an',
        '-c:v', 'libx264', '-preset', 'fast', '-threads', '3', '-crf', '16',
        '-pix_fmt', 'yuv420p', '-movflags', '+faststart', str(output),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as job:
        with job.stdin as stream:
            for p in shots:
                stream.write(p.read_bytes())
        if job.wait():
            raise RuntimeError('ffmpeg encoding failed')
    print(f'{len(shots)} frames, {len(shots) / 30:.2f} seconds')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ui', type=Path)
    parser.add_argument('media', type=Path)
    parser.add_argument('output', type=Path)
    params = parser.parse_args()
    render(params.ui, params.media, params.output)
