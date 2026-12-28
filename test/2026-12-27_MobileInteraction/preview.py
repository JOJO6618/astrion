"""Assemble synthetic Flutter frames, measuring only coordinates in the local reference."""
import argparse
import base64
import json
from pathlib import Path
import subprocess

import cv2
import numpy as np

# Consecutive frames are captured from real widget animations at 30 Hz.
# The last number holds the last frame in the movie only.
SEQUENCES = [
    ("expand", "展开过程", 16),
    ("nested", "工具分组", 16),
    ("formatted", "查看文件", 35),
    ("collapse", "收起过程", 16),
    ("complete", "仅留回复", 12),
    ("appear", "工具入场", 5),
    ("update", "新增工具", 0),
    ("running", "并行运行", 0),
    ("waiting", "等候正文", 0),
    ("settled", "首段正文", 7),
    ("finish", "自动折叠", 16),
    ("next", "切换工具", 14),
    ("model", "推理强度", 22),
    ("pull", "下拉", 5),
    ("swarm", "进入 Swarm", 14),
    ("slide", "横滑调档", 0),
    ("snapped", "吸附", 7),
    ("exit", "再次下拉", 4),
    ("reset", "退出 Swarm", 8),
    ("auto", "默认推理", 8),
    ("fast", "高速模式", 22),
    ("side", "工作区", 32),
    ("options", "更多菜单", 23),
    ("notice", "通知入场", 25),
    ("gone", "通知退场", 10),
    ("settings", "手机设置", 30),
    ("settings-index", "电脑设置", 30),
    ("initial", "对话首帧", 0),
]


def gap(a, y):
    """Offset between the first dark rows of the user line and elapsed label."""
    g = cv2.cvtColor(a, cv2.COLOR_BGR2GRAY)
    def top(start):
        row = (g[start:start + 33, 28:280] < 169).sum(axis=1)
        return int(np.flatnonzero(row > 4)[0]) + start
    return top(y + 90) - top(y)


def reference_frames(path):
    video = cv2.VideoCapture(str(path))
    assert int(video.get(cv2.CAP_PROP_FRAME_COUNT)) == 416
    measured = {}
    for i in range(127):
        ok, a = video.read()
        assert ok and a.shape == (1280, 592, 3)
        if 53 <= i <= 65 or 109 <= i <= 125:
            measured[i] = (video.get(cv2.CAP_PROP_POS_MSEC) / 1000, gap(a, 405))
    video.release()
    return measured


def make(frames, source, out, chrome=None, tray=None):
    out.mkdir(exist_ok=True, parents=True)
    data = out / "验收数据"
    data.mkdir(exist_ok=True)
    reference = reference_frames(source)
    timeline = []
    groups = []
    covered = set()
    measurements = []
    for key, title, hold in SEQUENCES:
        files = sorted(frames.glob(f"{key}_*.png")) or [frames / (key + ".png")]
        images, samples = [], []
        for i, file in enumerate(files):
            image = cv2.imread(str(file))
            assert image.shape == (1280, 592, 3)
            images.append(base64.b64encode(file.read_bytes()).decode())
            if key in ("complete", "expand", "collapse"):
                frame = {"complete": 53, "expand": 54, "collapse": 109}[key] + i
                sec, ref = reference[frame]
                observed = gap(image, 188)
                samples.append(dict(s=round(sec, 5), ref=[ref], render=[observed],
                                    error=[observed - ref]))
                measurements.append(dict(group=key, frame=i, **samples[-1]))
        groups.append(dict(name=title, key=key, images=images, samples=samples))
        covered.update(files)
        if key != "initial":
            timeline.extend(files)
            timeline.extend([files[-1]] * hold)

    initial = []
    checks = []
    for i in range(3):
        pair = [frames / f"{name}_{i}.png" for name in ("first", "after")]
        before, after = [cv2.imread(str(f))[155:1090] for f in pair]
        delta = int(np.any(before != after, axis=2).sum())
        checks.append(delta)
        assert delta == 0
        initial.extend(base64.b64encode(f.read_bytes()).decode() for f in pair)
        covered.update(pair)
    assert covered == set(frames.glob('*.png'))
    groups.append(dict(name="切换长对话", key="history", samples=[], images=initial,
                       labels=[f"第 {i+1} 轮 · {state}" for i in range(3)
                               for state in ("首帧", "稳定后")]))
    def include(folder, prefix, sections):
        if folder is None:
            return
        for key, title in sections:
            files = sorted(folder.glob(f"{key}_[0-9]*.png"))
            single = folder / f"{key}.png"
            if single.exists():
                files.append(single)
            assert files, key
            assert not covered.intersection(files)
            covered.update(files)
            images = [base64.b64encode(f.read_bytes()).decode() for f in files]
            groups.append(dict(name=title, key=f"{prefix}-{key}", images=images, samples=[]))
            if len(files) > 1:
                timeline.extend(files)
                timeline.extend([files[-1]] * 8)
        assert set(folder.glob("*.png")).issubset(covered)

    include(chrome, "phone", [
        ("hint", "占位文字连续移动"), ("focus", "跟随键盘展开"), ("line", "单行输入"),
        ("wrap", "当帧换行"), ("morelines", "继续换行"), ("shrink", "直接删行"),
        ("send", "发送气泡"), ("stream", "流式回复"), ("stop", "停止生成"),
        ("sidebar", "侧栏停稳"), ("explore", "更多页面"),
        ("home", "新对话"), ("typed", "输入文字"), ("multiline", "多行输入"),
        ("sent", "发送完成"), ("reply", "完整回复"), ("history", "侧栏列表"),
        ("search", "搜索"), ("menu", "对话菜单"), ("approval", "审批"), ("asta", "Asta"),
        ("compact_true", "紧凑小屏"), ("compact_false", "紧凑布局"),
        ("dark_true", "深色小屏"), ("dark_false", "深色布局"),
    ])
    include(tray, "tray", [
        ("menu", "加号菜单对齐"), ("photos", "展开相册"), ("back", "相册返回"),
        ("camera", "打开模拟相机"), ("return", "相机返回"), ("dismiss", "收回菜单"),
        ("collapse", "收回相册"),
    ])
    template = Path(__file__).parents[1] / "2026-12-27_MobileFrontend" / "review.html"
    html = template.read_text().replace("1.0.0", "1.1.1").replace("72.733", "13.887")
    html = html.replace("合成会话与模拟相机。空白区域给系统键盘留位。表中只比较能稳定定位的控件，单位为像素。",
                        "使用合成会话。展开、收起和仅留回复可加载第二段录屏对照。测量用户末行文字顶端到用时标签顶端的间距。")
    html = html.replace("label[group.key]||'附件面板 · 上沿'", "'末行到用时标签 · 垂直间距'")
    html = html.replace("/*data*/[]", json.dumps(groups, ensure_ascii=False, separators=(",", ":")))
    (out / "逐帧验收.html").write_text(html)
    (data / "measurement.json").write_text(json.dumps({
        "metric": "vertical distance from last user line to elapsed label in 592x1280 frames",
        "samples": measurements, "changed_pixels_y155_to_1089": checks,
        "total_frames": len(covered), "movie_frames_with_holds": len(timeline)
    }, indent=2))
    cmd = ["ffmpeg", "-v", "error", "-y", "-f", "image2pipe", "-framerate", "30",
           "-i", "pipe:0", "-an", "-c:v", "libx264", "-crf", "14", "-pix_fmt",
           "yuv420p", "-movflags", "+faststart", str(out / "Motion.mp4")]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as movie:
        for file in timeline:
            movie.stdin.write(file.read_bytes())
        movie.stdin.close()
        assert movie.wait() == 0
    print(len(covered), "unique frames,", len(groups), "groups,", len(timeline),
          "video frames,", len(measurements), "measurements")
    print("gap deviations", sorted({m["error"][0] for m in measurements}), "changed pixels", checks)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ["frames", "reference", "output"]:
        parser.add_argument(name, type=Path)
    parser.add_argument("--chrome", type=Path)
    parser.add_argument("--tray", type=Path)
    args = parser.parse_args()
    make(args.frames, args.reference, args.output, args.chrome, args.tray)
