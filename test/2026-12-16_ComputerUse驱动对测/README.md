# Astrion 桌面驱动选型与 macOS 实验

## 建议

首选 **Cua Driver**，固定版本，用受控子进程适配。当前 [设计评审稿](computer-use-full-design.md) 采用一个常驻工具 `computer_use`、30 种操作，附 63 项原生声明的逐项去向。`list` 按应用列出窗口，`connect` 选择目标。窗口控制范围默认完全，可手动切换为受限，两档读取能力相同。默认后台，保留实时画中画，暂不做录制。保留 open-computer-use 作为独立对照，不在运行时混用两个引擎。实测结果仅支持驱动选型。

- Cua 的读取按进程实例和窗口绑定，控件令牌带快照编号，支持增量、窗口坐标、显式后台投递、验证和操作后等待策略。失效窗口实验拒绝读取其他窗口。缺少辅助功能时，仍能对授权录屏的指定窗口截图。要同时判读 `degraded`、`degraded_reason` 和 `background_input`，遇到降级标记不能将空树当成真实无控件，也不能自动改用前台输入。
- open-computer-use 原生接口更小，主程序体积也更小。它允许按窗口读取，但后续动作以应用和当前会话中的元素索引为主，键盘接收目标另有约束。其包内 `Contents/Resources/THIRD_PARTY_NOTICES.md` 记载部分后台点击及按键的 SkyLight 代码源于 Cua。不开启系统光标。上游 1.1.7 的 [绘制实现](https://github.com/iFurySt/open-computer-use/blob/v1.1.7/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/SoftwareCursorOverlay.swift) 支持 `OPEN_COMPUTER_USE_VISUAL_CURSOR=0`，默认的队列式光标播放不符合本次产品决定。
- 使用 Cua 时把应用侧固有光标关掉。此次为 `mcp --direct --embedded`，该模式实测没有可用的桌面光标适配器。若改为服务型部署，需要另测 `serve --embedded --no-overlay`。Cua 的 [嵌入指南](https://cua.ai/docs/cua-driver/guides/use-the-sdk) 还区分直接运行与私有子进程，不要将二者混作同一次实测。

## 实验概况

2026-12-16，macOS 15.6.1、Apple Silicon，宿主 Astrion 1.0.4。本地 stdio 对接各自的官方 macOS 发行包。未接外部模型，无 API 等待。未安装全局服务，未配置开机启动，未启用锁屏操作。原始结果不含截图、用户输入、个人应用清单或凭据。

| 测项 | Cua Driver 0.76.3 | open-computer-use 1.1.7 |
| --- | --- | --- |
| 官方发行包 SHA-256 与签名严格校验 | 通过，GitHub 标记为 prerelease，非 nightly | 通过 |
| 包内主程序切片 | arm64、x86_64 | arm64、x86_64 |
| 主程序大小，不代表安装包增量 | 55,416,400 字节 | 7,672,672 字节 |
| 进程启动至完成 MCP 握手和列工具，中位数，6 次 | 15.82 ms | 12.71 ms |
| 工具数量，正常退出次数 | 63 个，6/6 | 12 个，6/6 |
| 仅有录屏权限时的窗口发现 | 命中测试窗口 | 要求辅助功能 |
| 仅有录屏权限时读取控件 | 降级并标记空树，无法操作 | 明确拒绝 |
| 仅有录屏权限时读取窗口图像 | 720 × 436，7/7 色块正确，排除首次后中位 84.26 ms | 第一次即拒绝，停止重复测试 |
| 不存在的窗口号 | 明确拒绝，未误取同应用的其他窗口 | 被授权检查提前拦截，不能判定窗口校验 |

握手耗时包含创建进程和工具枚举。这是当前机器的小样本，不能推算输入动作或任务完成速度。两款主程序均有 Intel 切片，本次只在 arm64 运行。发行包来源、摘要、签名、接口参数清单、6 次样本与退出码在 [contracts-mac.json](contracts-mac.json)。单窗结果在 [observe-no-ax.json](observe-no-ax.json)。

## 画中画采集

`Capture.swift` 调用 ScreenCaptureKit，只捕获测试应用 PID、Bundle ID、窗口号同时匹配的窗口，关闭音频和系统光标。`Probe.swift` 通过测试管道自主改变内容，采集程序从像素上识别蓝红交替，不把测试程序自发变化算作 AI 点击。每次收到一次变化，间隔约 90 ms 再发下一次请求。

| 帧率上限 | 首帧，含辅助进程启动 | 成功识别 | 内容变更指令到识别新帧的中位耗时 |
| --- | --- | --- | --- |
| 15 FPS | 348.72 ms | 12/12 | 39.60 ms |
| 30 FPS | 273.00 ms | 12/12 | 40.95 ms |

测的是原生采集与变化报告路径，未经过 Electron 显示、合成和动画。没有测持续满帧率、CPU 占用或用户实际看到的延迟。样本不足以得出 15 FPS 比 30 FPS 快。复用 Quick Chat 中初始化 AppKit 的顺序后通过复测。

## 授权与验收边界

初测宿主有屏幕录制权限，缺少辅助功能。用户在系统设置添加后，TCC 日志仍提示 `Failed to match existing code requirement for subject com.astrion.desktop and service kTCCServiceAccessibility`，错误 `-67050`。安装包自身签名严格校验通过。此阶段没有向任何窗口派发输入。见 [host-check.json](host-check.json)。

检查授权时应调用原生接口，再用真实控件验证，不能只看系统设置开关。建议发行前额外测试一次覆盖升级后的授权延续。不能将测试窗口的结果外推为微信、WPS、多窗口 Electron 或 Windows 已通过。

## 复测

在本工作树根运行。两个压缩包和解压后的 `.app` 保存于未跟踪的 `_experiments/cu-mac/`。若在其他工作树复现，先按 `contracts-mac.json` 中的 URL 和 `sha256` 下载校验，分别恢复至 `cua/CuaDriver.app` 和 `ocu/Open Computer Use.app`，压缩包保留为 `cua.tar.gz` 和 `ocu.zip`。驱动版本不同时应重新检查窗口绑定及光标设置。

```bash
src=test/2026-12-16_ComputerUse驱动对测
out=_experiments/cu-mac
app="$out/AstrionBenchTarget.app/Contents"
mkdir -p "$app/MacOS"
cp "$src/Info.plist" "$app/Info.plist"
swiftc -swift-version 5 -module-cache-path "$out/swift-cache" "$src/Probe.swift" -o "$app/MacOS/AstrionBenchTarget"
swiftc -swift-version 5 -module-cache-path "$out/swift-cache" -parse-as-library "$src/Capture.swift" -o "$out/Capture"
python3 -B "$src/contracts.py"
python3 -B "$src/observe.py"
python3 -B "$src/actions.py"
```

`actions.py` 只使用具体测试控件的编号。脚本会在缺少系统授权时输出 `skipped`。每个操作都从真实窗口回读计数、输入内容匹配与否、复选框状态、应用激活次数和窗口获得键盘焦点次数。禁止把跳过、定位失败、驱动调用返回或测试夹具自检当成点击成功。

## 授权后复测与最终选型（2026-12-16 21:33–21:47）

**本轮选择 Cua Driver 0.76.3 作为 macOS 验证基线。** 两款驱动均已确认辅助功能和屏幕录制许可。前面的缺权限结果作为历史对照保留。当前结论侧重目标在后台时的输入可靠性、进程变更后能否继续操作，以及是否有适合共享的控件和窗口身份机制。

### 同一窗口与进程的对照

| 实测项目 | Cua Driver | open-computer-use |
| --- | --- | --- |
| 读取三种目标控件，7 次 | 7/7，预热后中位 18.59 ms | 7/7，预热后中位 37.78 ms |
| 单窗截图色块，7 次 | 7/7，预热后中位 86.84 ms | 7/7，预热后中位 50.08 ms |
| 连续动作，含禁用和改名拒绝 | 15/15 符合预期 | 15/15 符合预期 |
| 不存在的窗口号 | 拒绝 | 拒绝 |
| 统一前后各读一次控件树，含中间点击，5 次中位数 | 305.28 ms | 181.85 ms |
| 同样步骤，中间改为字段赋值，5 次中位数 | 558.32 ms | 61.48 ms |
| 全新窗口以中文输入为第一个动作，3 次 | 3/3 完整写入 | 0/3 完整写入，3 次回执无错误但字段为空 |
| 应用重启后沿用原驱动，2 次 | 2/2 重新定位 | 0/2 重新定位，新建驱动后 2/2 成功 |

- 读取及窗口号校验见 [observe-ax.json](observe-ax.json) 和 [contracts-ax.json](contracts-ax.json)。首个读取用于预热。定位合格要求三类控件出现在同一快照。两款驱动默认树的输出范围不同，不按节点数量推论信息完整度。
- 同窗测试见 [continuous-mac.json](continuous-mac.json)。每款驱动各 6 次普通点击、3 次赋值、3 次复选框、禁用和改名各 1 次、默认等待点击 1 次。禁用和改名后两边都明确拒绝，计数保持 0。初版测试 [actions-mac.json](actions-mac.json) 把 AppKit 内部激活当成前台变化，先中止了 Cua 组。补充独立观测后，Cua 组 990 个、另一组 894 个实际采样点中，均未观察到测试应用成为系统前台，也未收到测试窗口成为键盘焦点窗口的通知。Cua 出现过应用内部激活，[focus-mac.json](focus-mac.json) 也能观察到这种差异。采样无法证明绝无瞬间干扰，未测用户同步打字或实际指针位移。
- [readback-mac.json](readback-mac.json) 统一了调用顺序。Cua 指定 `post_action_wait=none`，open-computer-use 设置 `OPEN_COMPUTER_USE_ACTION_READ_BACK=0`。上表的完整耗时从调用前读取至操作后读取返回，包含一次夹具身份确认。不含模型、动画、测试重置和最后的延迟复核。两边内部验证仍有差异。选择 Cua 意味着接受此样本中较慢的截图、点击和字段替换。
- [typing-new-window.json](typing-new-window.json) 初测发现一次未报错却空白，再用 [cold-input-mac.json](cold-input-mac.json) 做三轮。每次重建驱动和后台窗口，先读字段，再用 `type_text` 输入“星河 Astrion 42”，检查结果并隔 1 秒复核。Cua 使用字段令牌和后台模式。open-computer-use 按工具设计用定向 `sky_key`，事先确认其快照将 ProbeText 标为聚焦。后者每次都出现一次窗口获键通知，系统前台均未切换。其 `set_value` 和已操作过窗口的一次 `type_text` 均能成功。这一差异只适用于本夹具和这组参数。不能将未报错当成已写入，也不宜盲目重发。
- [restart-mac.json](restart-mac.json) 使用相同的应用标识和新的进程及窗口号。每次等待 450 ms 后读树，原连接列窗并再等 650 ms 重试，另建连接读取同一个仍存活的窗口。open-computer-use 原会话两次均报告窗口不属于该应用，新会话成功。未定位其内部根因。
- 画中画采集在两项权限具备后再次验证，15 与 30 FPS 上限各识别 12/12，变化到达中位耗时 40.12 和 41.38 ms。仅为采集实验，未实现画中画界面或动画。AI 鼠标仍按画中画内显示、默认立即执行和可选串行设计。Windows 尚未实测。

使用前文编译步骤及同一测试目录，执行 `python3 -B "$src/actions.py"`、`python3 -B "$src/focus.py"`、`python3 -B "$src/restart.py"`、`python3 -B "$src/readback.py"`、`python3 -B "$src/cold_input.py"`。逐个执行以保持唯一测试应用。后台写入只使用夹具控件和固定文本。
