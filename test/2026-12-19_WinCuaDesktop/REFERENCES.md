# Windows 电脑操作参考与讨论纪要

2026-12-19，实验前记录。适用基线为 Astrion Windows x64 工作树测试版，Cua Driver 0.76.3，提交 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`，`astrionWindows=2`。本页记录证据、产品方向和待验证问题。实机结论另记在同目录 README。

## 已确认的产品方向

- 继续复用并适配 Cua 源码。Astrion 负责可信身份、权限、接管、回读和预览。网页继续使用原有浏览器工具。
- 暂时关掉 Cua 绘制在真实桌面上的彩色鼠标，保留 Astrion 预览的指针动画。之前用同一目录包对照启动，默认发现 `Cua.AgentCursorOverlay`，加 `--no-overlay` 未发现。当前产品启动参数仍未修改。真实前台占用提示和紧急停止应独立于鼠标特效。
- 保留单窗后台操作，增加类似远程桌面的真实活动桌面观察与实时预览，目标包括桌面图标、开始菜单、任务栏、托盘、普通弹窗和跨应用工作。尽量后台，必要时可使用前台键鼠，尊重显式仅后台要求。桌面功能尚未开放。不能用整屏裁剪充当单窗截图。
- 开启电脑操作不自动授予任意整屏内容访问。自身保护、应用授权、窗口范围、只读与用户接管继续生效。系统安全确认由用户处理。桌面权限如何呈现、未授权像素怎样排除，仍需设计与实验。

## 两个本机案例

1. `conv_20261219_090049_805`。首次搜索米哈游只返回卸载入口。连接 `explorer.exe` 的 `Program Manager` 后找到了两个桌面 ListItem。两次 `invoke` 都走后台 accessibility，返回 `dispatched_unverified`。动画不能证明已打开，记录也没有证明这两次调用一定失败。后续另走系统命令，出现 `consent`、`cursor_unavailable`，最后一次有启动进程退出码 0 和 HYP 进程但未确认可操作主窗。不能将后来的 UAC 直接归因给首次图标操作。Explorer 的桌面窗口只代表一个窗口，不能代表屏幕上所有前台内容。
2. `conv_20261219_090842_830`。未启动时中文名、英文名和 exe 名均没有结果，`launch_app` 得到 `unknown_application`。系统启动后窗口可见。此前一次对照为 Cua 原始 372 条，其中 138 条打包应用，适配后共 184 条，其中 3 条带完整应用标识。采样包含运行实例与去重差异，不能把差值当作漏掉的软件数量。
3. [当前适配器](../../desktop-electron/src/computer-use/windows-apps.js)把 Cua 的 `bundle_id` 当成完整 AUMID，而 Windows 打包应用的该字段可能仅为包族名，完整标识在 `launch_path`。带参数的快捷方式又被纯 exe 规则排除。上游还可能按同一 exe 去重，丢失同一启动器的不同入口。应区分可发现、可安全启动、进程存在、可操作窗口四种状态。

## 外部依据及可信边界

|来源|可借鉴的事实或问题|不能据此推断|
|---|---|---|
|[OpenAI 官方电脑操作说明](https://developers.openai.com/codex/computer-use) · [macOS 发布说明](https://openai.com/index/codex-for-almost-everything/)|Windows 在活动桌面占用前台，需要目标可见。macOS 支持后台。应用授权与系统权限分开，普通应用可用 exe 名，打包应用用 AUMID。用户可接管，不能替用户完成管理员认证。|没有证据证明 Codex 公开了任意桌面坐标控制、完整桌面直播或使用 trycua 执行器。|
|[第三方 Sky 适配器](https://github.com/RS-Nocsi/codex-cua-mcp) · [架构分析](https://github.com/RS-Nocsi/codex-cua-mcp/blob/main/docs/ARCHITECTURE.md)|第三方整理出 `list_apps`、`list_windows`、`get_window`、`get_window_state` 等接口。窗口、截图引用和控件索引各有用途。|第三方协议包装及其审批策略不等于官方实现。未取得完整原生源码。|
|[微软 AUMID 文档](https://learn.microsoft.com/en-us/windows/configuration/store/find-aumid)|开始菜单只覆盖其中注册的入口。包清单可有多个 Application.Id，须用包族名和具体 Id 拼成完整标识。|不能给所有包硬套 `!App`，也不能将所有注册条目视为能安全启动。|
|[Codex #47299](https://github.com/openai/codex/issues/47299) · [#48660](https://github.com/openai/codex/issues/48660)|用户复现未运行时清单不含 Speedtest，已知 AUMID 仍能启动。另有原生枚举整体不可用的报告。|未证实存在固定 40 条上限，不能把空结果当成未安装。|
|[Codex #67092](https://github.com/openai/codex/issues/67092) · [#36603](https://github.com/openai/codex/issues/36603)|用户复现目标控件树正确、画面却属于遮挡窗，以及所属弹窗可见但因 HWND 不匹配拒绝点击。应分离截图来源、窗口身份与瞬时命中。|具体截图后端与根因未获确认，不能仅凭同 PID 放宽窗口范围。|
|[Codex #62207](https://github.com/openai/codex/issues/62207) · [#68239](https://github.com/openai/codex/issues/68239) · [#68397](https://github.com/openai/codex/issues/68397)|用户观察到视觉指针与真实指针不同步，建议紧凑的占用提醒、Esc 停止和跨对话前台排队。|并发排队为社区提案，未证实为已交付功能。|

## 实验问题

- 关闭浮层后，主屏全景能否准确反映遮挡、窗口出现和消失？原图与缩放图采用哪种输入坐标？单次桌面截图适不适合实时预览？
- 桌面输入认谁为目标？在观察与执行之间改变遮挡，用合成窗口检查误投风险。前台键盘、滚轮、拖动分别怎样验证效果与指针恢复？
- 用合成窗口模拟受保护目标，区分 Cua 自己的浮层排除、系统窗口捕获保护和 Astrion 的按实例隔离。真实用户画面不落盘、不回传。
- 同一时间比较 Cua 原始清单、当前 Astrion 转换、系统开始菜单与 AppsFolder、快捷方式。统计漏项原因和来源重合，保留最少量示例，不导出个人软件清单或命令行。检查已知入口、同 exe 不同参数、打包应用和同名歧义。
