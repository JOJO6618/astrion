#!/usr/bin/env python3
"""Real two-Host ``view_video`` E2E over the shared remote-workspace fixture.

This reuses the complete two-Host fixture implemented by
``two_host_view_image_e2e`` (real Hosts, loopback Relay, synthetic account,
shared media chunking and deterministic model recorder).  Only the media
profile changes: Host A and Host B both contain ``assets/same-name.mp4`` with
different valid, synthesized H.264/AAC MP4 files.  Host B's file is larger than
one 480 KiB shared-media chunk.

Assertions:

* the model received one ``video_url`` whose decoded bytes are byte-identical
  to Host B's MP4 (SHA-256 and length), not Host A's;
* the tool result carries a verified remote media reference with kind
  ``video``, MIME ``video/mp4`` and the target device/workspace/path;
* both synthesized files are valid MP4s that decode without errors;
* Host A's same-name MP4 is byte-for-byte unchanged;
* Host B's source MP4 is byte-for-byte unchanged.

No product source or Git state is modified; only an isolated temporary root,
temporary MP4s and the optional evidence file are written.
"""
from __future__ import annotations

import argparse
import hashlib
import shutil
import subprocess
import sys
import tempfile
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import two_host_view_image_e2e as media  # noqa: E402

VIDEO_PATH = "assets/same-name.mp4"
VIDEO_MODEL_KEY = "video-e2e"
CHUNK = media.CHUNK
FFMPEG = shutil.which("ffmpeg")


def synthesize_mp4(path: Path, *, color: str, frequency: int, duration: int, noise: int) -> None:
    """Render a deterministic synthetic H.264/AAC MP4 with ffmpeg."""
    assert FFMPEG is not None, "ffmpeg is required to synthesize the video fixture"
    command = [
        FFMPEG,
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        f"color=c={color}:s=320x240:r=24:d={duration}",
        "-f",
        "lavfi",
        "-i",
        f"sine=frequency={frequency}:sample_rate=48000:duration={duration}",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "24",
        "-keyint_min",
        "1",
        "-sc_threshold",
        "0",
    ]
    if noise:
        command.extend(["-vf", f"noise=alls={noise}:allf=t"])
    command.extend(
        [
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-shortest",
            str(path),
        ]
    )
    subprocess.run(command, check=True, timeout=60)
    decoded = subprocess.run(
        [FFMPEG, "-v", "error", "-i", str(path), "-f", "null", "-"],
        capture_output=True,
        timeout=60,
    )
    assert decoded.returncode == 0, decoded.stderr.decode(errors="replace")


def write_video_host_files(hosts: dict[str, dict]) -> tuple[bytes, bytes]:
    if FFMPEG is None:
        raise RuntimeError("ffmpeg not found; cannot synthesize the video fixture")
    with tempfile.TemporaryDirectory(prefix="astrion-video-fixture-", dir=media.TMP_ROOT) as tmp:
        a_path = Path(tmp) / "a.mp4"
        b_path = Path(tmp) / "b.mp4"
        synthesize_mp4(a_path, color="0x101010", frequency=997, duration=1, noise=0)
        synthesize_mp4(b_path, color="0x202020", frequency=440, duration=5, noise=8)
        a_video = a_path.read_bytes()
        b_video = b_path.read_bytes()
    assert a_video and b_video
    assert a_video != b_video
    assert len(b_video) > CHUNK, len(b_video)
    for key, data in (("a", a_video), ("b", b_video)):
        path = hosts[key]["workspace"] / VIDEO_PATH
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    return a_video, b_video


def video_profile() -> media.MediaProfile:
    return media.MediaProfile(
        kind="video",
        tool="view_video",
        path=VIDEO_PATH,
        mime="video/mp4",
        model_key=VIDEO_MODEL_KEY,
        multimodal="video",
        probe="REMOTE_VIEW_VIDEO_PROBE",
        part_type="video_url",
        noun="video",
        bytes_label="mp4",
        write_files=write_video_host_files,
    )


def verify_mp4(path: Path) -> str:
    assert FFMPEG is not None, "ffmpeg is required to verify the video fixture"
    checked = subprocess.run(
        [FFMPEG, "-v", "error", "-i", str(path), "-f", "null", "-"],
        capture_output=True,
        timeout=60,
    )
    assert checked.returncode == 0, checked.stderr.decode(errors="replace")
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_acceptance(root: Path, evidence: Path | None = None, profile=None) -> list[str]:
    return media.run_acceptance(root, evidence=evidence, profile=profile or video_profile())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true", help="keep the isolated temporary root")
    parser.add_argument("--evidence", type=Path, default=None)
    args = parser.parse_args()
    if FFMPEG is None:
        print("BLOCKED: ffmpeg not found; cannot synthesize a valid MP4 fixture", file=sys.stderr)
        return 2
    media.TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-view-video-", dir=media.TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        report = run_acceptance(root, evidence=None)
        a_path = root / "workspace-a" / VIDEO_PATH
        b_path = root / "workspace-b" / VIDEO_PATH
        a_hash = verify_mp4(a_path)
        b_hash = verify_mp4(b_path)
        assert a_hash != b_hash
        report = report + [
            f"synthesized_a_mp4_sha256={a_hash}",
            f"synthesized_b_mp4_sha256={b_hash}",
            f"synthesized_b_mp4_bytes={b_path.stat().st_size}",
            f"synthesized_b_mp4_chunks={(b_path.stat().st_size + CHUNK - 1) // CHUNK}",
        ]
        if args.evidence is not None:
            args.evidence.parent.mkdir(parents=True, exist_ok=True)
            args.evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
    except Exception:
        keep = True
        print(f"\nFAILED; isolated root kept for inspection: {root}", file=sys.stderr)
        traceback.print_exc()
        return 1
    finally:
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)
    print("\n".join(report), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
