# Windows 解锁后的 Cua 桌面实测

2026-12-19，Windows 11 x64，独立工作树 `experiment/computer-use-windows-probes`，Mac 基线 `f78b4ef9`。继续使用 [Cua Driver 0.76.3](../2026-12-19_WinComputerProbe/CUA.md) 和 [Windows 实验适配器](../2026-12-19_WinCuaApps/windows-cua.mjs)。未修改产品、上游驱动或浏览器控制工具。已有记事本未参与本轮。

## 解锁后的输入

第一次[原样复测](../2026-12-19_WinCuaApps/text-unlocked.json)中前台改投已收到回执，旧夹具却报告 `exact=false`。旧断言只接受整框替换，忽略了预置的 `seed`。加上区分插入与替换的回读后，六个新建 Electron 桌面测试窗的[三轮对照](text-results.json)均通过。未记录任何用户窗口的标题或文本。

- 直接输入 `UIA-中文`，3/3 插入到位置 0，保留原文，长度 10。旧断言对这种操作会误报。
- 先 Ctrl+A，3/3 读回选中 4 个字符。随后输入，3/3 整框精确等于目标文字，长度 6。
- 9 次输入和快捷键均先收到 `background_unavailable`、`effect=refused` 和前台建议，再由实验适配器对同一目标改投一次。每次在测试窗关闭前约 350 ms 回读，9/9 前台句柄和鼠标位置与调用前相同。仅对比起止状态，不能证明操作期间没有短暂抢占。

## Word 和 Win32 菜单

[Word 第一轮](word-right.json)和[第二轮](word-repeat.json)各用一份新的未保存文档。先用 Word COM 定位选区，根据 Cua 截图大小与窗口边界映射到图像坐标。Cua 右键后，两个新增 `Net UI Tool Window` 均未返回元素。重新观察文档主窗口得到 45 个菜单项，其中只有一个目标“字体”。Cua 通过元素令牌点击，2/2 检测到字体对话框。实验宿主负责取消、检查正文和选区字体名称并清理文档。两轮右键和菜单调用均成功使用后台投递，驱动回报 `unverifiable`，由窗口和文档独立确认效果。

[WinForms 两组](pointer-visible.json)[原生事件](pointer-covered.json)中，各收到一次按钮点击、120 px 窗内拖动及一次右键弹出。拖动虽请求后台，驱动实际回报 `global_input`，不能将请求模式当成输入路径。未测跨应用文件拖放。

[直接读取标准菜单](native-menu.json)时，Cua 对 `#32768` 窗口返回错误，未取得元素令牌。针对自建的唯一选项菜单，先验证前台、所属进程、菜单句柄、项数和文字，再由 Cua 按下方向键。确认该项高亮后才按回车。[初测](menu-keys.json)与[两轮复测](menu-repeat.json)均打开一次、执行一次、自动关闭。多级菜单及多选项需要单独验证。

## 遮挡滚轮的错误与适配

每次使用两个受控窗口，滚动前确认落点在遮挡窗内。两个窗口独立记录滚轮事件。滚轮增量 120 表示一个标准滚轮刻度。

| 覆盖关系 | 直接按前台建议投递 | 先激活并核对命中再投递 |
|---|---|---|
| [同进程两窗](wheel.json) | 3/3 目标为 0，遮挡窗为 120 | 3/3 目标为 120，遮挡窗为 0 |
| [同一夹具的不同进程](cross-process.json) | 3/3 目标为 0，遮挡窗为 120 | 3/3 目标为 120，遮挡窗为 0 |

[实验补充逻辑](wheel.py)调用 Cua `bring_to_front`，用系统前台句柄和 `WindowFromPoint` 确认已命中目标，复核锁态和归属，再由 Cua 发送滚轮。试验结束时核对原前台，跨进程的归还由[对照宿主](cross_process.py)负责。该逻辑目前只覆盖自建窗，未进入通用 JS 投递路径。正式适配时应按实际图像、DPI 和客户区换算落点，校验子控件根窗口、接管状态与窗口生命周期。只有原前台仍有效且用户没有自行切换才尝试归还。不能把 `unverifiable` 当作已生效，也不要盲目重复滚动。

## 复现条件

沿用[上一轮依赖和隔离条件](../2026-12-19_WinCuaApps/README.md)。在已解锁 Windows 桌面逐个运行，各组会短暂使用前台和指针，需避免并行执行。Word 组跳过已有实例。脚本会覆盖对应实验 JSON，复测前应保存旧结果。

```powershell
python -B text_cases.py 3
python -B word_context.py
python -B pointer_cases.py
python -B native_menu.py
python -B menu_keys.py
python -B wheel.py
python -B cross_process.py
```

这些结论限于本机一次会话、一套 Windows 和 Cua 版本。尚未验证真实用户并发操作、多屏混合缩放以及集成到 Astrion 后的授权、接管和取消链路。
