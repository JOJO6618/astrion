# Windows Cua 真实应用实验 · 2026-12-19

基线为 `experiment/computer-use-windows-probes`，提交 `f78b4ef9`，与拉取时的 `origin/experiment/computer-use-macos-drivers` 一致。使用[已校验的官方 Cua Driver 0.76.3 x64](../2026-12-19_WinComputerProbe/CUA.md)，按 `mcp --direct --embedded` 运行。Windows 11 x64。测试目录内的代码是适配实验，未修改 Astrion 产品或上游发行物。未开启 Windows 版产品入口，未进行打包验收。

## 复用哪些 Mac 测试

- [实机记录](../2026-12-17_ComputerUse实机/README.md)包含系统计算器、TextEdit 合成文档和自建 AppKit 程序。本轮对应 Windows 计算器、记事本和前轮 WinForms 夹具。
- [菜单并发记录](../2026-12-18_后台菜单并发/README.md)和[右键记录](../2026-12-17_Cua后台右键/README.md)涉及 Word、Chrome、Electron 等。本轮使用 Word 独立未保存文档，Chrome 和 Electron 直接打开同一个 [Matrix417 本地页面](../2026-12-18_后台菜单并发/web/index.html)，增加 Edge 对照。覆盖代表场景，未复现全部 70 种菜单动作。网页仅作为桌面应用测试样本。

## Windows 实测

| 目标 | Cua 实际动作和应用回读 | 未通过或边界 |
|---|---|---|
| 计算器 11.2607.0.0 | [两次逐键](calc-adapted.json)[确认](calc-confirm.json)均得到 2 → 2 → 3 → 5。两次都从单独的新实例确认恢复到 Energy | 早期首测等号后树降级。调整读取节奏后能读回 5。恢复时旧窗导航报 `tool_invocation_failed`，单独检查发现 UWP 进程挂起。恢复逻辑按新窗口重查原模式，没有重放算式 |
| 记事本 11.2609.11.0 | [随机命名的临时文本](notepad-adapted.json)只在当前选中的测试标签及初始正文匹配时赋值，输入“星河 Astrion 42”，点击「文件 → 保存」，磁盘读回逐字一致，测试标签关闭 | 系统记事本会恢复已有标签，此次保留了含其他标签的进程。测试结果未保存其他标签内容。测试文件名可能出现在最近记录中 |
| Word 16.0.20625.20206 | [初期适配](word.json)将 1 秒预算得到的空树重读为 252 个元素。[JS 联测](word-final.json)读取字体、字号，点击加粗再还原，由 Word COM 验证选区和正文。[字号](word-menu.json)展开后列表项 16 → 53，[字体](word-font.json)16 → 518，均发现新 `Net UI Tool Window` | 列表数为整树的 ListItem 总数。字体组合框显示值发生变化，[独立回读](font-confirm.json)确认选区实际字体、东亚字体、大小、粗体、斜体和正文不变。未验证 Word 右键弹出的字体对话框 |
| Chrome 159.0.8154.58 | [冷启动](chrome-final.json) 7 → 22 节点，菜单由 Open417 到 Done417，选项列表展开 | 右键被遮挡，方向键不支持后台，未确认选中 Select417 |
| Edge 159.0.4402.55 | [冷启动](edge-final.json) 6 → 21 节点，同一菜单打开、执行、关闭，列表展开 | 右键、方向键同 Chrome。直接设值也未改变选中结果 |
| Electron 35.7.5 | [冷启动](electron-final.json) 6 → 16 节点，普通菜单打开、执行、关闭。[默认点击](electron-adapted.json)能打开选择列表 | 显式 expand 报错，默认点击选项未确认生效。[中文输入](text-final.json)后台投递明确拒绝，已选前台路径，锁屏阻止实际发送 |

## 结论与适配

**优先低干扰，确有必要时按单步切前台。** [windows-cua.mjs](windows-cua.mjs) 通过 [桥接](bridge.mjs) 和 [隔离宿主](verify.py) 调用真实 Cua。Python 仅负责测试目标的创建、校验、传输和回读。计算器和记事本另用 Python 测试器直接调用同版本 Cua。没有把原生 API 取代为主执行器。

1. 去除 Windows 不接受的 `screenshot_format`。Chromium 首次未发现 `in_web_content` 时约 300 ms 后再读一次。Word 的空树出现明确降级且不完整时将单次重读预算提高到 7500 ms。只复查观察结果，不重放动作。
2. 未指定投递时先用后台。对 `background_occluded`、`background_unavailable`，同时要求 `isError`、`effect=refused`、`escalation.recommended=foreground`。重新校验目标、边界和会话后，同一动作同一目标最多改投一次。忽略驱动建议中的新参数。显式要求后台或前台时尊重原要求。未确认、超时、权限、接管和窗口身份变化不能盲目重放。
3. [早期 Electron 对照](electron-adapted.json)实际发送了前台右键，返回 `tool_invocation_failed`。后续独立检查确认 `WTS SessionFlags=0` 且前台为 LockApp。参见 [微软会话标记](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/ns-wtsapi32-wtsinfoex_level1_w)。早期失败没有同步锁态，不能断定全部由锁屏导致。最终测量均记录锁定状态，前台路径在发送前返回 `session_locked`。当前能证明改投决策生效，无法证明解锁后的前台事件送达。需要在正常解锁会话复测。
4. [14 个离线用例](windows-cua.test.mjs)覆盖明确拒发、同目标仅一次前台重投、显式模式、接管、未确认不重发、观察重试和身份验证。实验仅覆盖目标夹具，不具备产品的完整授权体系。接入时须保留 Astrion 的控制范围、审批、取消、接管和自身保护，复核 Cua 扩展握手并记录每步真实投递方式。Mac 现有默认值和行为未改变。

## 复测

在本目录用原生 Windows Node、Python 3.12、pywin32、psutil 及[前轮依赖](../2026-12-19_WinComputerProbe/README.md)。前台组应在正常解锁且无其他输入时运行。实验会新建应用窗口，可能移动焦点。先保存原始 JSON 再重跑同名入口。

```powershell
node --test windows-cua.test.mjs
python -B desktop_state.py
python -B verify.py chrome edge electron word
python -B text_probe.py
python -B confirm.py
```

`editor.py` 会跳过已有记事本，不应为复测而强关用户窗口。`run_apps.py`、`recheck.py` 和 `explore.py` 是早期对照，保留用于解释失败记录。最终投递逻辑以 `windows-cua.mjs` 和 `verify.py` 为准。`*-final.json` 中 `blocked` 表示未向驱动发出该条前台请求，`mode` 仅表示拟采用的方式。
