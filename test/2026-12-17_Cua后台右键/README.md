# macOS 上的后台原生右键对照

2026-12-17，macOS 15.6.1 arm64，Microsoft Word 16.100.1，Cua Driver 0.76.3。以下数据来自本机实验。两份补丁均未接入 Astrion，当前测试包仍使用官方驱动。

**专用虚拟屏上的 Word 可以在后台打开原生右键菜单并执行「字体…」。同时让前台收到系统点击、让菜单保持可用的测试为 0/7。** 真实用户的实体鼠标尚未参与复验。不能把这组数据推广到所有应用或所有操作。

## 结果与证据

[逐轮 JSONL](results.jsonl) 仅含测量数据。用 `python3.11 -B test/2026-12-17_Cua后台右键/verify.py` 可离线复算，无需图形权限。

| 场景 | 实际结果 | JSONL 行号 |
| --- | --- | --- |
| 官方原版，自建 AppKit 编辑器 | 物理屏遮挡、另一块屏完全不重叠，坐标与控件右键共 4 次，均在派发前拒绝 | 1–7 |
| 同源码自编译未修改版 | 虚拟屏两条路径都拒绝，与发行版一致 | 8–12 |
| 首版补丁，自建编辑器 | 物理屏两次拒绝，虚拟屏两次真实打开菜单、执行 `MarkSelection417` 并关闭 | 13–20 |
| 官方原版，Word | 同一选区换屏，两种右键共 4 次 `context_menu_would_raise_window`，没有菜单帧 | 21–30 |
| 首版补丁，Word | 坐标右键成功，20 个菜单项，选中「字体...」后读到真实模态框。元素右键仍被 `element_disabled` 拒绝 | 31–42 |
| 首版补丁，Word 配对试验 | 5 轮有效，另 1 轮前测失败未发右键。系统点击的 3 轮，2 轮点击到达后菜单关闭，1 轮菜单保留但前台未计数 | 43–56 |
| 第二版，Word 配对试验 | 6 轮有效。系统点击的 4 轮，3 轮点击到达后菜单关闭，1 轮菜单保留但前台未计数 | 57–70 |
| 第二版，纯 Cua 菜单操作 | 用 `get_window_state` 找到 20 个菜单项，唯一匹配「字体...」。用 Cua 点击该项，独立探针确认字体框打开，再取消 | 71–75 |
| 官方原版，菜单栏直调 | `invoke_menu` 调「格式 → 字体...」完整复测 2/2，字体框都已打开。此时前台点击两次均收到，未采到焦点转移 | 76–87 |

配对试验共 11 轮有效。全部都打开了真实 Word 菜单，前台应用没有切换，前台窗口没有报告失去 key 状态，未采到指针位置变化。**11 轮都采到了 Word 暂时持有键盘焦点。** 其中无并发点击及 PID 定向前台左键各 2 轮，4 轮均可执行菜单命令。另 7 轮经系统分发的左键，5 轮菜单关闭，2 轮前台未收到点击。7 轮的前测与后测共 14 次点击全部送达。第 47 行的前测失败说明合成事件本身也可能漏收，不能据此断言某一次左键一定被 Word 吞掉。

| 驱动 | 开菜单时采到的最长连续焦点偏离范围 | 系统点击和菜单均可用 |
| --- | --- | --- |
| 仅区分独立屏，5 轮 | 93.631–108.567 ms | 0/3 |
| 另加提前归还，6 轮 | 2.966–9.689 ms | 0/4 |

`key_open.longestUs` 是非对照进程首次采样到再次采到对照进程间的时长，包含调度延迟。`maxGapUs` 记录实际采样间隙，部分间隙超过 100 ms。以上是观察范围，不代表精确持续时间、系统上界或键盘实际丢键数。未采到切换也不保证全程零干扰。没有采集真人键盘内容、鼠标轨迹或存储文档截图。物理屏重叠负对照中有一次检测到指针位置变化，驱动当次拒绝了操作，来源未确定，未归入虚拟屏配对组。

## 实验设计和适用范围

- [第一份补丁](cua-0.76.3-lab.patch) 只在既有原生上下文菜单拒绝分支里，针对 `AXTextArea` 检查父进程传入的临时屏幕 ID 和序列号。要求匹配本实验虚拟屏的厂商和产品号、屏幕非镜像非主屏、目标全窗位于独立屏内、前台在其他屏、无额外同进程普通窗口及该屏其他普通窗口。检查当前按键焦点、鼠标按下状态和光标位置，保留原来的焦点保护。环境变量是实验参数，不能充当多会话系统的授权证明。
- [第二份补丁](early-release-lab.patch) 叠加在首版上。在已放行的特定进程接管键盘时，让 Cua 提前调用已有归还函数。只在实验进程内标记一次，最多两秒。该标记按 PID 关联，尚不能证明通知一定属于同一操作。没有防止后续其他应用点击取消菜单，不能用于正式版本。
- [MenuLab](MenuLab.swift) 运行两个独立进程。`menuWillOpen`、`menuDidClose` 和命令计数确认真实动作。前台测试窗在 Astrion 空闲时短暂接管前台，实验只计算建立对照后至清理前的变化。[FrontProbe](FrontProbe.swift) 观察窗口顺序并发送定向点击。[FocusMeter](FocusMeter.swift) 读取 WindowServer 当时的键盘归属，不读取按键。
- [SystemClick](SystemClick.swift) 把自建测试窗移至静止指针下，两次验证前台进程、唯一窗口、标题、命中区和指针状态后，通过 `cghidEventTap` 合成一次左键。它经过系统分发，仍区别于实体鼠标。`pre`、`during`、`post` 分别是菜单前、菜单中、关闭后，数组内容是发送程序退出码和前台计数增量。`[0,0]` 表示程序发出了事件但未测到接收。
- [WordProbe](WordProbe.swift) 只认本工作树合成 RTF 的完整文档路径、进程和窗口号。选中 `Astrion`，取 `AXBoundsForRange` 中心，用实际截图像素换算。配对组由独立探针点击右键菜单中的「字体...」并确认真实对话框，纯 Cua 组由驱动直接点击。所有字体对话框均取消，不应用或保存格式。
- 原用户实例的文档前有模态框，未对其派发右键或关闭对话框。另起测试实例，测试完成后核对合成文件 SHA-256 `7e283270d7913dff79187d9b819f77d745fbae54b380dda950ef72aedbb9bdd1` 未变，仅正常退出该实例，原 Word 的两个窗口仍在原位，最终只剩原主屏。初次字体框切换时 `AXDocument` 短暂不可读，另一次菜单栏实验清理时身份查询失败，均重新核验。未完成校准或清理的探索轮次不并入配对数据。

## 复现

使用干净的隔离目录，避免与现有实验副本混用。在 Astrion 工作树根执行，需已构建的 macOS `host` 和 `display`。源目录使用 Cua 提交 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf` 的解压副本，不在嵌套 Git 仓库中打补丁。取 `libs/cua-driver/rust`、`libs/cua/Cargo.toml`、`libs/cua/crates/{cua-agent-setup,cua-home,cua-proto,cua-telemetry}`、`libs/cua/skills`、`libs/images/sandbox-images.json` 和 `libs/cua/crates/cua-teleport/src/ux/targets.json`。锁文件 SHA-256 为 `76c650298510761f8d881ae12e2d3504c3a97aac58b7b9c4a383e3c01df0c8c4`。本机两组都用已装的 Rust 1.98.1 stable，上游固定工具链为 1.97.1。官方对照程序路径由既有 `transport.py` 提供。

```bash
t=test/2026-12-17_Cua后台右键
out=_experiments/cu-menu-lab
rust="$out/src/libs/cua-driver/rust"
cargo +stable fetch --locked --manifest-path "$rust/Cargo.toml" --target aarch64-apple-darwin
bash "$t/build-lab.sh" fixtures
bash "$t/build-lab.sh" base
bash "$t/build-lab.sh" experiment
git apply --check --directory="$out/src" "$t/early-release-lab.patch"
git apply --directory="$out/src" "$t/early-release-lab.patch"
(
  export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=5
  cd "$rust" && cargo +stable build --locked --offline -p cua-driver --bin cua-driver
)
cp "$rust/target/debug/cua-driver" "$out/cua-driver-early"
```

图形实验在专用空闲时段进行。测试窗会短暂显示在物理屏，系统点击模式只在自建窗内触发，需已有辅助功能和屏幕录制权限。新实例若尚未公开 `AXTextArea`，先等页面加载，在合成正文中点一次并重新确认。命令运行期间不要切换前台。测试结束确认路径、退出仅为测试新建的实例。

```bash
cp -n "$t/MenuLab417.rtf" "$out/MenuLab417.rtf"
open -g -n -a '/Applications/Microsoft Word.app' "$out/MenuLab417.rtf"
python3.11 -B "$t/experiment.py" official
python3.11 -B "$t/experiment.py" base --screen virtual
python3.11 -B "$t/experiment.py" experiment
python3.11 -B "$t/word.py" official
python3.11 -B "$t/word.py" experiment --screen virtual --font
python3.11 -B "$t/paired.py" experiment none pid system system
python3.11 -B "$t/paired.py" early none pid system system
python3.11 -B "$t/commands.py" context
python3.11 -B "$t/commands.py" bar
```

两版分别通过 `platform-macos` 的 `key_focus_guard` 10 项和 `menu_raise` 7 项。Astrion 的修改限工具定义、技能与文档，相关 Rust 库 2 项、Node 集成 26 项、技能格式校验通过。未改变投递逻辑、预览、工具注入和正式驱动，未重新打包。若用户只要求打开字体面板，菜单栏直调是可单独验证的路径。用户指定真实右键时必须如实报告限制，不能静默替换。建议向上游先提供复现及测量结果，保留生产拒绝条件。
