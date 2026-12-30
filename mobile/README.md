# Astrion Remote

[手机端开发进度与接手说明](PROGRESS.md)记录了 1.1.7 的交付位置、验证范围和待办。

本工程使用 Flutter 构建独立的 iOS 和 Android 应用。手机直接绘制对话、输入栏、历史、任务和附件界面，随包携带 Dart 代码、图标和资源。首次打开可以离线进入连接页。打开已配对电脑时可先显示本机预览，联网后读取 Host 的当前对话快照，再接续运行中的任务。运行模型和执行工具仍需电脑在线。

## 连接与使用

1. 填写已有 Relay 的 HTTPS 域名或带端口的地址。直连电脑时填写已部署可信 HTTPS 的 Host 地址。服务须实现 `/.well-known/astrion-remote` 协议 1。应用界面和卡片渲染器随包分发。仅 HTML 文件、`show_ui` 和 `show_html` 卡片使用隔离的系统网页视图。
2. 使用 Relay 的账号密码登录。新设备按[配对说明](../docs/astrion_remote.md)生成配对码，在电脑确认后核对完整指纹。Host 设置了密码时还需输入电脑密码。本版暂不支持仅有通行密钥的账号。
3. 首次进入首页打开 Chat。更多页可进入 Agent 并选择工作区。未固定 Agent 时，从 Asta 或更多返回首页会恢复之前的 Chat 或 Agent 对话。Agent 固定到底栏后，首页和 Agent 分别恢复自己的对话。左上角或向右滑动打开历史，长按对话可管理记录。Asta 依赖电脑端已启用的 Asta。任务动态可查看运行、确认或完成状态，切换对话后可返回正在运行的任务。
4. 在设置中选择语言、深浅色、触感与减弱动态效果。通知需要单独开启。附件选择、拍摄、听写在使用时申请系统许可。Chat 每次至多九个附件，其中至多一个视频。Agent 和 Asta 可混发图片、视频和普通文件，图片和视频不设数量上限，普通文件每条至多九个。单文件大小和系统选择器自身限制仍然生效。
5. 混发需要配套更新 Host。支持图片时，模型直接接收每条消息的前九张图片。仅发视频且支持原生视频输入时直接接收第一个视频。其他媒体提供路径或附件链接，按需调用可用工具阅读。Agent 运行中引导只传路径。旧 Host 可能会截断超额附件。

## 手机上的对话与设置

- 在「设置 → 这台手机 → 多图展示方式」选择横向画廊或单张翻页。默认横向画廊。单项用 `<show_media src="demo.mp4" />`，同类多项用 `<show_media><image src="a.png" /><image src="b.gif" /></show_media>`，也可整组使用 `video` 或 `audio`。无扩展名的单项用 `type` 指明类型。影音用 `poster` 指定图片封面。原有 `show_image` 继续可用。
- 工作区影音通过已有 Remote 身份与文件接口分段读取。每个播放器只为单项资源开临时手机回环地址，退出时关闭，Android 仅为 127.0.0.1 保留明文例外。网络影音使用系统支持的直链，建议 HTTPS。原生解码能力随系统和编码变化。点击播放后对不超过 10 分钟、8 MiB 且长度已知的音频尝试提取波形，临时文件用后清理，无法取波形时保留进度条。见 `test/2026-12-29_MobileShowMedia/`。
- 在「设置 → 这台手机 → 应用图标」选择形象、颜色及可用背景。选项只改变预览，点「应用图标」才会切换桌面图标。要恢复杏橘贴脸，先选「恢复默认」，再点「应用图标」。选择只影响当前手机。
- 正文和展开的上下文摘要支持 Markdown，分隔线使用细线。代码块右上角可以单独复制代码。流式输出时只对新增文字做短暂淡入。上翻摘要可以停留阅读，滑回底部后继续跟随新增内容。点「回到最新」直接到达长对话尾段，再平滑滚到最新一行。滚到底时输入栏上方多留一行。
- 侧栏用蓝色呼吸点表示运行中，转圈表示加载中。Chat 和 Agent 成功完成后，尚未在这台手机上查看的对话显示静止绿点。打开对话并加载最新内容后绿点消失。首次连接时已完成的历史对话不会批量标绿。普通列表和搜索结果都可以点标题附近的空白切换对话，标题上下覆盖整行高度。点状态圆点或远处留白不切换。
- iOS 与 Android 使用同一套透明加号和应用内菜单。iOS 26 起顶栏按钮、输入栏和底栏选中项使用 Liquid Glass。正文可以滚到输入栏背后，常规玻璃自动模糊背景并调节亮度，方便阅读正在输入的文字。两端正文下界沿左下圆角、底部横线和右下圆角裁切，键盘上方去掉全宽模糊。底栏外层透明无框，iOS 选区滑过时局部折射图标，Android 使用实色选区和实心选中图标。支持点击、横拖和长按固定项。iOS 14 起顶栏菜单由 UIButton 触发，iOS 17.4 起回复、长按和短选项用 UIMenu，旧系统使用系统操作表。收起所属区域后，子菜单随之关闭。设置页保留 UISwitch。Android 普通聊天页在右上角菜单切换对话模式。
- 两端的加号菜单、照片和相机保持相同布局。Android 使用 Flutter，iOS 从加号开始由独立 UIKit 弹窗承载 PhotoKit 网格、AVFoundation 取景、拍摄确认和照片飞入。在 iOS 打字时点加号，菜单在键盘上方原位展开。点空白处可继续输入，进入照片、相机或文件选择时才收起键盘。选图与拍摄从同一容器连续展开，支持多选、切换镜头、重拍和系统文稿选择。受限相册可管理授权或进入系统选择器。校验、附件草稿和发送共用 Dart，见[原生附件回归](../test/2026-12-30_MobileAttachmentSurface/README.md)。
- 应用内底部弹窗与引用来源共用 Flutter 组件。关闭键与右上圆角同心，模型搜索框与左上圆角同心。长工作区列表和任务列表支持向上拉伸。模型面板顶部横条可拖动，横拖推理滑轨调整档位，下拉滑轨切换 Swarm。iOS 的推理分段控件和默认推理、高速模式、Swarm 开关在面板升降时也使用原生控件。iOS 16 及以上从顶栏菜单打开面板时，菜单立即消失，面板随后按原动画升起。点菜单外部取消时保留系统收回动画。系统按 iOS 版本提供玻璃效果。
- 点击句尾引用可查看本组来源及其摘要。网页交给系统浏览器，Agent 文件使用对话的工作区和输出时的工作树。引用到具体行时只展示指定行段，PDF 可指定打开页。Chat 仅可读取自身媒体。正文支持公式、Markdown 图片、`show_image`、`show_file` 和文件链接。两类画布在原文档里更新。`show_ui` 可边生成边看，带脚本的 `show_html` 等待完整内容。只有显式启用脚本且已经闭合的画布才运行脚本，切换主题保留当前交互。画布禁止联网和读取本机文件。
- 侧栏打开后缓存一帧正文，不写入文件。iOS 保持同一个 UIKit 模糊视图。Android 将模糊效果一起缓存。列表独立滚动，后台任务继续同步。关闭侧栏时恢复最新画面。
- 设置从底部弹出，子页在同一个面板里切换。左上返回上一级，右上关闭整个面板。下拉或轻点外部也可关闭，表单有未保存更改时先确认。
- Chat 和 Agent 的欢迎语随手机当地时段或星期变化。设置「我的称呼」并打开「使用自定义称呼」后，问候中偶尔会带上名字。Agent 问句放不下工作区名称时，名称显示在下方的切换入口。从这里切换工作区会保留空白页，草稿按工作区分开。
- 新对话输入草稿时保留欢迎语和工作区入口。发送时立即显示“正在发送”，回执到达后平滑收起。等待首条输出时显示扫光文字“等待响应”。
- 正在运行的 Agent 收到引导后，手机先保留气泡，等当前任务写入记录后接续下一步。现有 Host 仅回传排队数量，客户端以本次任务新增的引导原文和顺序匹配。切到其他工作区不会带走气泡。

- 在左侧 60% 区域横向右滑展开侧栏，纵向偏移过大时取消。左滑关闭或点右侧留白。各工作区可独立平滑展开和折叠。长标题只在所属行内接收点击。搜索与翻页保持工作区隔离。
- 一轮工作结束后默认保留发起消息和最终回复。点击「用时」展开过程，连续的思考和工具归入同一行，再点开查看各步参数和结果。收起工作过程也会收起内部工具。不会改写电脑上的原始消息。需要常看过程时，在设置中关闭「完成后折叠工作过程」。
- 展开单个工具可查看文件差异、命令输出、待办进度、子智能体结果和媒体详情。点按搜索结果打开网页，长按复制网址。代码、差异和长文本有独立复制按钮。MCP 和其他工具有额外业务字段时，可展开「结构化结果」查看脱敏 JSON。跨电脑编辑仅展示实际收到的内容。详见[工具详情回归](../test/2026-12-29_MobileToolResults/README.md)。
- 「电脑端界面与消息显示」中的系统消息选项沿用 Host 偏好，支持完整、简略、隐藏普通通知、全部隐藏。内部上下文不会变成用户气泡。
- 输入栏只显示模型名和推理强度。点开后，模型按提供商分组，点击组头可展开或收起。左右拖动或点击滑轨选档，默认推理由模型决定。支持高速模式的 ChatGPT 模型可单独打开高速模式。Agent 中可点击 Swarm，或从滑轨下拉到出现松手提示再释放。当前任务锁定模型时仍能按 Host 能力切换 Swarm。
- 语言、外观、工作过程折叠、触感、减弱动态效果等保存在本机。提供商、模型、MCP、工作区、记忆、统计与其他电脑设置通过已配对的 Host 读取，修改会影响电脑端，受当前账号和设备权限约束。桌面专用功能按页面提示在电脑上处理。
- 应用内提示位于顶栏按钮右下方，可向上轻扫收起。锁屏通知由操作系统展示。
- Agent 对话右上角「… → 权限与执行环境」可查看和修改运行模式、权限、执行环境和网络权限。已有任务的权限切换按电脑返回的待生效状态显示。新对话首次发送前只改本次选择。「设置 → 工作区与权限」仍然管理新对话默认值。
- Chat、Agent 右上角「… → 上下文」显示已用 Token 和上限、累计输入和输出、缓存输入与命中率、总花费。Agent 面板每 5 秒核对一次统计与账本，Chat 使用自身快照，未提供的金额显示为「—」。订阅额度按电脑的显示开关和来源选择 ChatGPT / Codex 或 OpenCode Go，每分钟更新。面板关闭后停止查询。
- 已有对话空闲时可修改深度压缩阈值或使用当前默认值。Agent 可手动压缩，任务进行中由电脑安排执行。流式摘要和整页分别跟随底部，上翻一层不会取消另一层的跟随。
- 有待处理事项时，从输入栏上方进入审核或回答。单次完全访问会标注权限范围。计划被截断时可按需查看电脑上的完整文件，客户端会核对请求身份和预览前缀。任务动态按活动工作区查询待答问题和待审计划，锁屏提醒不带文件或正文。

## 同步与离线

- 回到前台刷新当前对话、重新连接、发现其他设备发起的新一轮任务或补齐缺失的事件时，顶部提示「正在同步最新进度」。正常的任务轮询和工具更新不弹提示。

- 运行中的 Agent 对话会直接合并连续的工具准备、意图和启动事件。涉及工具结果提交、审批、压缩、游标缺口或无法确认归属的变更时，重新获取电脑上的正式快照。旧版 Host 返回完整历史时，手机逐条核对后复用相同内容。任务轮询间隔保持不变。
- 空轮询不触发页面刷新。正文和工具状态变化时，列表结构稳定就只更新变化的行。新行插入、分组或完成时正常调整布局。历史和实时进展分别按变化写入缓存，保存失败可以重试。相关测量见[运行中对话回归](../test/2026-12-28_MobileRunningOpen/README.md)。
- 网络层只做 API、会话和附件传输。Relay 路由绑定当前设备，保留 Cookie、CSRF 校验和大 JSON 分块读取。切换或注销不复用其他电脑的会话。服务端同时支持新手机应用和原 Remote 网页。
- 设备安全存储按服务、账号与电脑隔离。已配对的启动先显示加密快照。联网校验身份、配对指纹、设备窗口及 Host 会话成功后才允许业务写入。离线时不能获知另一端刚完成的撤销，重新联网时复核。
- 仅保存手机打开过的对话，按最后打开时间保留 24 小时。完整正文不按条数或字符截断，Chat 保留整棵消息树，Agent 保留已提交消息和当前显示内容，Asta 先显示最新 60 条再分批补齐更早记录。历史和正在生成的内容分别压缩并用系统 AES-GCM 加密，写入应用私有缓存目录。未引入手机 SQLite。系统腾出空间、缓存过期或损坏时，联网后重新加载。退出登录清除缓存与密钥。
- 工作区、最近对话列表和首屏摘要只负责快速展示，可以限量。完整对话文件独立保留。任务运行中定期更新当前进展，任务完成、离开或退到后台时保存最新内容。重新打开时先显示本地记录，写操作、审批和任务游标以重新核验的电脑快照为准。草稿单独在停止输入 350 ms 后保存。
- 新版 Host 在 Agent、Chat 打开或恢复，以及 Chat 任务轮询时接受 `mobile_sync`。有效缓存只补有变化的正文，同时更新显示和游标。电脑重启后可核对本地历史前缀，发生编辑或重排时按消息指纹找出缺失内容。任务仍按 `from` 读取新增事件。Asta 按 `revision` 拉取变化，重置后按新身份重建。首次、缓存过期或不完整、旧版 Host 走完整快照。Relay 无需更新。详见[同步协议](../docs/astrion_remote.md#手机端对话与附件同步)。
- 侧栏启动时预读列表。长按对话标题可置顶或取消置顶，与同一台电脑共用记录。手机关闭「显示 Chat 模式」后，仍可从置顶打开 Chat。空白页选择器可以在工作区与 Chat 之间切换。已有对话翻到末尾后继续上拖，圆环变为新建图标后松手打开空白页，回拖可取消。
- 附件保留来源和下载定位，不批量预取原件。支持分段的普通文件按 4 MiB 读取，临时文件用于系统分享和 PDF 预览。视频附件展示封面与时长，点击后按需分段播放。分享或预览结束后回收临时文件，异常退出留下的文件在下次初始化时清理。图片按需解码预览。已移除或失去访问权限的原件无法从缓存恢复。历史视频封面、置顶 Chat 的独立标题查询、Asta 普通文件和会话级外部原件需要配套 Host。
- 前台活跃任务通常在上一请求结束后 180 ms 再轮询，等待处理时为 850 ms，失败按次数退避。任务索引有运行任务时约每 3 秒检查，空闲时约每 6 秒检查。发送中保留乐观气泡，首次投递和重试复用请求标识。无法安全重投时只核对结果。
- 后台提醒依赖系统调度。iOS 使用 BGAppRefreshTask，Android 使用 JobScheduler，周期请求为 15 分钟，系统可能推迟或跳过。没有接入 APNs 或 FCM。系统通知显示对话标题和事件类别，标题为空时显示 Astrion Remote。锁屏能否看到标题取决于系统预览设置。点击时重新确认设备并打开对话。系统权限、低电量模式和强制退出会影响送达。

## 构建

工程已包含 241 款图标的运行资源，日常构建直接使用。默认杏橘贴脸的母图保留在 iOS 的 `AppIcon.appiconset`。经典银色款使用两端原有各尺寸资源和构建 29 的 Flutter PNG，同步工具始终跳过它。其余 239 张 1024 像素 RGB 母图放在 `artwork/app_icons/`，按永久标识命名，不进入应用包。

更新 Asta 图稿时，在本目录使用 Python 3.9+ 和支持 WebP 的 Pillow 9.1+ 运行 `python3 tool/sync_app_icons.py`。工具同步 iOS 图标、Android 启动资源与别名、Flutter 预览。仅刷新 239 个 iOS 备用图标集可加 `--ios-only`。每套使用 11 张 RGB PNG 覆盖 iPhone 和 iPad 的 16 个系统槽位，相同像素尺寸共用文件。不要把这些母图放回资源目录或另加 1024 像素槽位。用 `flutter test --no-pub ../test/2026-12-28_MobileAppIcons/` 验证目录、尺寸、格式和选择器。

本地验证使用 Flutter 3.35.7、JDK 17、Xcode 26.3 和 CocoaPods。目标为 Android API 24 起，iOS 13 起。构建 49 在 iOS 上用 `FLTEnableMergedPlatformUIThread=false` 测试独立的 Dart UI 线程。[Flutter 3.38](https://docs.flutter.dev/release/release-notes/release-notes-3.38.0) 已移除这个开关，升级前须移除配置并回归真机动画及插件。对照方法见[线程验证](../test/2026-12-29_MobileThreadSplit/README.md)。

使用 `pubspec.lock` 和 `ios/Podfile.lock`，在本目录执行以下命令。

```sh
flutter pub get
dart analyze lib
flutter build apk --release --target-platform android-arm64
pod install --project-directory=ios
flutter build ipa --release --export-method development
```

Android 的应用 ID 是 `com.cyjai.astrion.mobile`。每版一个 ARM64 APK，位于 `build/app/outputs/flutter-apk/app-release.apk`。Release 依赖本机环境 `ANDROID_KEYSTORE_PATH`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS` 和 `ANDROID_KEY_PASSWORD`，沿用旧 Android WebView 发行证书。不要提交密钥、导出私钥或回退到调试签名。首次安装正式密钥签发的包时，同包名调试版不能直接覆盖，卸载会清除本机数据。

Android 自动检查独立于 Relay 和电脑登录。冷启动及前台每六小时检查，后台跨过检查时间在返回时补查。只按用户操作下载，支持暂停和续传。关闭新版提醒和「稍后再说」都忽略当前构建，软件更新页仍可手动下载。历史仅展示日志，不提供旧版下载。没有强制更新。测试方法和清单格式见 [Android 更新回归](../test/2026-12-30_RemoteAndroidUpdate/README.md)。

iOS 的应用 ID 是 `com.cyjai.astrion.astrionMobile`。在 `ios/Runner.xcworkspace` 选择自己的开发团队，或通过 Xcode 命令行设置 `DEVELOPMENT_TEAM`，使用相应的签名与描述文件导出开发 IPA。只有描述文件内登记的设备可在有效期内安装和运行。应用无需依赖 Web 前端构建。

### iOS 开发包按机型导出

同一份签名归档可同时导出通用版和机型版。把下面的路径换为实际 `.xcarchive` 和新的输出目录。`--model` 填硬件型号，示例为 iPhone 15 Pro Max。不要填设备序列号或 UDID。

```sh
python3 tool/export_ios.py build/ios/archive/Runner.xcarchive \
  --model iPhone16,2 --output build/ios/verified-export
```

导出工具检查签名、版本、机型支持清单、编译后的图标尺寸、原生主图与经典款 PNG 和 241 张预览。两包均通过后输出 `universal/` 和 `iPhone16-2/`，各含 IPA 和 `SHA256SUMS`。用对应机型包安装，保留通用包供其他已登记设备使用。这个流程仅验证本地开发分发，App Store 发行前需另行核对营销图标和签名要求。

## 验证

[手机界面回归](../test/2026-12-27_MobileNavigationRecovery/README.md)覆盖主页切换、选择器首帧、摘要排版、流式渐显、代码复制、滚动余量和原生菜单接管触摸。[连续更新与手势回归](../test/2026-12-28_MobileVisualContinuity/README.md)覆盖回弹时追加摘要、长列表逐帧回底、弹窗几何、正文裁切、图标折射和画布复用。

原生菜单点按与侧栏滚动的模拟器验证见 [UIKit 交互测试](../test/2026-12-27_MobileNativeMenus/README.md)。 底栏、附件、模型控件、开关和展开工具的验证见 [iOS 玻璃控件验证](../test/2026-12-27_MobileGlassControls/README.md)。

从 `mobile/` 执行。桌面端修改准备、运行或电脑操作文案后，先执行 `node tool/sync_tool_status.mjs` 重新同步。弹窗耗时与平台视图计数见[底部弹窗回归](../test/2026-12-28_MobileSheetMotion/README.md)。逐帧顶边位移、键盘交接和系统菜单触发见[入场测试](../test/2026-12-28_MobileSheetEntry/README.md)。系统菜单的关闭时序和模拟器录屏分析见[顶栏与输入栏对照](../test/2026-12-28_MobileMenuHandoff/README.md)。

```sh
node tool/sync_tool_status.mjs --check
node --test ../test/2026-12-27_MobileToolIntent/sync.test.mjs
flutter test --no-pub --concurrency=1 ../test/2026-12-27_Mobile*/ ../test/2026-12-28_Mobile*/ ../test/2026-12-29_MobileGalleryHandoff/
xcodebuild -workspace ios/Runner.xcworkspace -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -only-testing:RunnerTests test
```

联调的二进制位置与测试隔离说明见[对话用例](../test/2026-12-27_MobileConversations/README.md)。以下命令从仓库根目录运行。无临时 Host 的常规测试会跳过这七个联调用例。

```sh
node mobile/tool/sync_web_icons.mjs --check
python3 -B test/2026-12-27_MobileRemote/run_relay.py
for suite in Conversations/relay Conversations/phone_relay Alerts/relay_alerts ConversationDisplay/cross_workspace Settings/settings_pages Settings/settings_relay Controls/controls_relay
do
  python3 -B test/2026-12-27_MobileRemote/run_relay.py --flutter "test/2026-12-27_Mobile${suite}_test.dart" || exit 1
done
```

设计参数见[手机界面规范](DESIGN.md)。动效验证见[工具与模型](../test/2026-12-27_MobileInteraction/README.md)、[模型交互](../test/2026-12-27_MobileModels/README.md)、[界面测量](../test/2026-12-27_MobileFrontend/README.md)、[侧栏快照与输入](../test/2026-12-27_MobileSidebarPerformance/README.md)与[附件测量](../test/2026-12-27_MobileAttachments/README.md)。界面测试使用合成记录。设备上的实际相机、照片编码、权限和锁屏提醒需另外验证。
