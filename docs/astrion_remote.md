# Astrion Remote 手机访问与设备配对

新版 [Astrion Remote 手机应用](../mobile/README.md) 在 iOS 和 Android 本地运行，内置前端、排版和动画。用户在手机上输入 Relay 的 HTTPS 域名，登录并确认配对，或输入可直接访问的 Host HTTPS 地址。应用使用相同的 Rust Host 接口与配对通道。下文中设备网页、静态文件、通行密钥和旧 Android 应用的操作说明仍适用于对应客户端。

手机和普通浏览器可以登录自建 Relay，从设备列表打开已配对电脑上的 Astrion。模型请求、对话、任务及审批仍由这台电脑的 Host 处理。网页请求和响应经过 Relay，部署者需要信任这台中转服务器。

## 部署 Relay

准备一个固定域名，例如 `relay.example.com`，将它解析到 HTTPS 反向代理，安装该域名的证书。所有电脑共用这个域名和端口。用户在 `https://relay.example.com/` 登录，从设备列表进入 `https://relay.example.com/d/<设备 ID>/`。更换 Relay 域名会影响已有通行密钥和设备配对。

下载并解压适合服务器的 Relay 包（Linux x86_64 或 macOS Apple Silicon）。首次部署时运行下面两条命令，`bootstrap` 会输出 15 分钟内有效的首位管理员邀请码。升级已有实例时，仅用新程序运行 `serve`，沿用原 HTTPS 来源、端口和原数据目录。账号、注册关系、配对公钥都保存在该目录，Unix 权限为 `0700`。

```sh
./astrion-relay bootstrap ./relay-data
./astrion-relay serve ./relay-data https://relay.example.com 8142
```

自行编译时，在装有 Rust 和 OpenSSL 开发库的机器上，从仓库根目录执行 `cargo build --locked --release --manifest-path backend-rust/Cargo.toml -p astrion-relay`，然后进入 `backend-rust/target/release/` 运行上述命令。

Relay 监听 `127.0.0.1:8142`。在已有 nginx 的 HTTPS `server` 中加入以下配置，证书路径按部署填写。保留原始 Host 头，包括自定义 HTTPS 端口。Relay 的每次传输最多承载 16 MiB 正文，设备回包使用 Base64 编码，反向代理应给编码后的请求留出空间。配对网页可以分块读取更大的对话响应。

```nginx
server_name relay.example.com;
client_max_body_size 24m;
location / {
    proxy_pass http://127.0.0.1:8142;
    proxy_http_version 1.1;
    proxy_set_header Host $http_host;
    proxy_read_timeout 60s;
}
```

在 Relay 首页点击「使用邀请码注册」，选择密码或通行密钥。管理员可继续签发有效期 24 小时的注册邀请码。账号和凭据归该 Relay 管理。

### Android 应用内的通行密钥

密码和普通浏览器的通行密钥可以直接使用。若要让 Android 应用内的通行密钥关联这个域名，部署者可以在 Relay 服务环境中设置 `ASTRION_REMOTE_ANDROID_CERT_SHA256`，取值为所分发 APK 签名证书的 SHA-256 指纹，可使用连续十六进制或冒号分隔格式。用 Android SDK 的 `apksigner verify --print-certs <APK>` 可核对指纹。重启 Relay 后，访问 `https://relay.example.com/.well-known/assetlinks.json` 可核对包名 `com.cyjai.astrion.remote` 和指纹。Relay 用同一指纹校验 Android 的签名来源。应用内注册与登录还需要设备上支持 WebAuthn 的 WebView 和系统凭据提供方。[Android 官方配置说明](https://developer.android.com/identity/sign-in/credential-manager-webview)

## 打开电脑上的 Astrion

1. 在 Relay 网页登录，点击「生成设备配对码」。配对码有效期为 5 分钟。
2. 在电脑 Astrion 的「设置 → 系统 → 远程控制」点击「配对中转」，填写域名、设备名称和配对码。App、电脑和独立设备命令行都接受 `relay.example.com`、`relay.example.com:8443` 或完整 HTTPS 来源。
3. 回到 Relay 设备列表，点击「刷新」。核对两端显示的完整设备指纹，匹配后点击「确认配对」。电脑下次上报心跳后，再次刷新即可点击「打开 Astrion」。
4. 在 Android Remote App 填入同一域名，点击「连接」。App 验证 `/.well-known/astrion-remote` 后，在应用内打开首页。可在这里注册、登录、选电脑，操作这台电脑自己安装的 Astrion 界面。地址页与应用内工具栏均有「用浏览器打开」，点击后系统浏览器打开服务器首页。两边分别保存登录状态，首次在另一边打开时需要登录。已有的独立 HTTPS Host 也可以直接填写。

Host 配置了密码时，无论它由桌面应用还是 Web 服务启动，手机首次打开这台电脑都要在 Host 登录页输入该密码。未配置密码时，已登录 Relay 的用户可以从已确认配对的设备直接进入。手机与电脑使用同一套工作区、权限、审批和设置。Host 在本机保存私有会话 Cookie，并继续校验网页操作的 CSRF 凭据。

手机关闭页面或系统结束 App 后，电脑继续处理已受理的任务。重开 App 后点「连接」，从设备列表再次打开这台电脑。有效登录和查看记录均保留时，可继续原来的 Agent 或 Chat 对话。也可以直接收藏地址栏里的设备对话路径。若登录已过期，用原账号登录后，从设备列表进入并选择原对话。

设备页常驻可拖动的悬浮操作入口，展开后可返回设备列表或刷新当前页面。应用内 push/replace、查询参数、hash 和前进后退同步外层地址与状态；整页跳转保留旧界面直到新页面完成挂载，失败时保留原页面和地址并显示错误。

设备页面运行在不透明来源的浏览器沙箱里。Relay 只为当前标签绑定的已配对电脑传递网页请求，电脑自己的登录 Cookie 留在电脑内。两个设备可以在不同标签同时打开，各自保存界面偏好和上次查看记录。从旧子域名版升级后，在原设备列表重新点击「打开 Astrion」即可建立新版设备网页会话。

Relay 网页和 App 登录在连续 30 天未使用后过期；有效浏览器请求把服务端期限和登录 Cookie 一起续为 30 天，设备心跳和静态资源请求不续期。Host 密码登录同样按 30 天空闲续期；Host 当前把密码会话保存在内存，重启 Host 后仍需重新验证密码。退出 Relay 或撤销设备会同时撤销相应的设备网页会话。清空浏览器站点数据也会触发重新登录。

使用组织 CA 签发的证书时，可以在启动 Host 或独立设备程序前设置 `ASTRION_REMOTE_CA_FILE`，指向该 CA 的 PEM 文件。手机端的地址检查和随后打开的浏览器各自验证 HTTPS 证书。面向普通 Android 用户部署时，使用 Android 系统和浏览器均信任的证书。

### 配对网页读取大对话

目标机的 Host 与它提供的网页一起更新。现有 Relay 透传 `X-Requested-With`、`Content-Type` 和 `Content-Encoding` 即可。Agent 和 Chat 共用 `static/src/utils/remoteResponse.ts`。仅配对网页的同源 `/api/` GET 在未设置 `X-Requested-With` 时声明 `Astrion-Parts-1`。上传、静态资源、附件、非 JSON 响应和旧网页沿用原来的 16 MiB 限制。

- `backend-rust/src/web_auth/remote.rs` 对已协商的 200 JSON 响应，在超过 16 MiB 时保留同一份响应，返回清单。每个 Host 配对网页适配器共享 256 MiB 待取缓存，单份上限也是 256 MiB。只对至少 128 KiB 且压缩后更小的 JSON 或分块使用 gzip。限额以压缩前字节计。
- 网页按偏移量顺序读取 4 MiB 一块的数据，校验长度后再解码完整 JSON。续读由配对适配器内部处理，逐次校验有效的 Host 登录、设备网页会话及原 Cookie。错序、跨会话和过期请求均被拒绝。最后一块取走、取消或空闲 45 秒后回收。中断不重跑原请求，切换对话时沿用原请求的 AbortSignal 和快照归属检查。
- Host 超限、缓存繁忙、登录失效和过期分别返回 413、503、401、410 的 JSON 错误。其它适配器异常返回带错误正文的 502。前端遇到无效 JSON 时保留 HTTP 状态。
- 旧 MCP 图片由历史展示投影移除内嵌字节，展开工具时按对话和调用读取。新结果使用媒体库。回归见 `test/2026-12-16_RemotePayload/`。

### 手机端对话与附件同步

[Flutter 手机端](../mobile/README.md)只缓存用户打开过的对话。账号、服务、配对设备和对话作用域彼此隔离。工作区目录、最近列表和首屏预览可以限量。完整消息和实时显示另存为加密文件，按上次打开或回到前台访问的时间保留 24 小时，后台轮询不延长时间。读取时拒绝过期文件，应用启动和运行时清理过期内容。应用被终止期间的清理留到下次运行。缓存不恢复审批权、写入许可或任务游标。

从构建 28 起，Agent 通过 `GET /api/tasks/{id}?from=N` 收到工具准备、意图和启动事件后，先核对当前工作区、对话、任务、事件序号、窗口与提交边界。仅对可完整合并的批次更新当前显示，工具字段对应 `runtime/chat.rs` 的 `ChatProgress`。未知工具状态、审批、工具结果、重试、压缩和游标不连续等情况仍按原有规则同步快照。合并失败不提交部分工具变化。历史复用局限于本次打开的页面，工具结果随其配对关系单独失效。没有版本信息时逐条比对完整内容。所有路径继续独立接收游标、任务终态和审批状态。见[运行中对话回归](../test/2026-12-28_MobileRunningOpen/README.md)。

Agent 的 `GET /api/conversations/{id}/bootstrap`、Chat 的 `GET /api/chat/conversations/{id}` 与 `GET /api/chat/tasks/{id}?from=N` 支持可选查询参数 `mobile_sync`。不带此参数的客户端保留原响应。构建 26 首次传 `v2`，有完整本地历史及对应指纹时传 `v2.<version>.<count>`。Host 先获取获准读取的权威快照，再由 [mobile_sync.rs](../backend-rust/src/mobile_sync.rs) 编码。Chat 任务响应在 `data.view` 中携带快照。`display`、任务状态、分支信息和事件游标均随本次请求更新。

- `mobile_history.version` 标识按作用域和消息顺序生成的历史版本，`count` 是恢复后的消息总数。`hashes` 仅对应实际返回的正文。首次请求中 Agent 的 `messages` 或 Chat 的 `document.messages` 提供完整历史。旧 Host 没有 `mobile_history`，仍返回完整历史。
- 有 `base` 时，手机按 `runs` 的顺序恢复历史。`[offset, length]` 复用旧数组从零起算的连续区间，`[-1, length]` 顺序消费响应里的新消息。未被引用的旧记录删除，区间可以重排。同一旧位置不可重复消费。客户端核对基线、区间、数量和身份，失败后重新获取完整快照。
- Host 的内存索引只保存作用域和消息指纹、版本及访问时间，最多 4096 个版本，消息指纹合计最多 64 MiB，保留 24 小时。手机正文不受此索引容量限制。若版本完全相同则无需旧索引。构建 25 的 `v1` 在旧索引缺失且版本不同时返回完整历史。
- `v2` 在 Host 重启或指纹被淘汰后，先用本地条数和版本核对历史前缀。若仅有追加，仍然直接返回增量。前缀已变动时，`recover` 只列出当前指纹序列。手机用同一对话缓存匹配旧位置，按 `v2.<version>.get.<起点>-<长度>_<起点>-<长度>` 分批请求缺少的正文。每批按同一作用域重新取快照，核对版本、总数和 `selected` 区间，版本变化时收到 `retry` 后重新协商。客户端只提交完整合并后的结果和最后一次同步快照所带的显示及游标。过期、损坏或缺少必要指纹的本地缓存需重建。
- Asta 通过 `revision` 和 `/api/asta/changes` 同步。第一次先显示最近 60 条，再通过 `before` 分批取更早的内容。旧页不推进修订号。新版 Host 在读取前后核对重置状态与对话身份，客户端丢弃不再属于当前对话的结果。
- 下载按需发起，支持范围请求时每次请求 4 MiB，核对 `Content-Range`、长度和服务器提供的 `ETag`。普通文件逐段写入专属临时目录，分享和 PDF 预览使用文件路径，完成或失败后清理。视频点击后通过当前连接按需取片段播放。图片仍需解码显示。媒体沿用原访问检查。`/api/download/file` 读取会话单独授权的外部原件时复核签名、文件身份和当前权限。`GET /api/asta/messages/{id}/files/{index}` 通过消息记录定位文件并校验访问条件。原件被移除或授权失效后，缓存不能恢复原件。
- 发送视频的预览复用原件读取地址与鉴权。`X-Requested-With: Astrion-Video-Cover-1` 选择轻量 JSON，字段为 `jpeg`（Base64）和 `seconds`。兼带 `Range: bytes=0-0` 限制只支持原件范围请求的旧 Host，支持封面的 Host 直接返回完整的小图 JSON。取帧复用 FFmpeg 的文件句柄、协议限制和并发控制，长边最多 512 像素，单次限时 15 秒。
- 侧栏使用 `/api/personalization` 的 `sidebar_pinned_conversations`，按工作区与对话编号识别。`GET /api/chat/conversations/{id}/metadata` 返回 `id` 和 `title`，无需 Chat 列表或正文。手机本地目录最多 67 份，常驻保护工作区目录、置顶和 Chat 列表。首屏预览另保留 20 份，完整正文沿用 24 小时访问期限。

`GET /api/asta` 的 `activity` 保留实时状态。任务等待或状态暂空时，`activity_hint` 可提供本次任务最近一次回复之后的最后一项工具或思考状态，`activity_after` 为该任务最近已发布的助手消息 ID。手机据此区分同批收到的下一步活动和已被正文替换的旧活动。只保留最新一项，不重放全部工具。旧 Host 缺少这两个字段时，手机仍保留已看到的意图。临时状态不写进历史或离线缓存。

现有 Relay 已透传查询参数、Range 和响应头，无需更新中转服务或提高原有单次响应上限。Agent、Chat 的历史增量和新增的原件下载路径需要配套 Host。旧 Host 连接仍可使用手机本地缓存。

## 从另一台电脑使用共享工作区

两台电脑在同一个 Relay 账号下配对后，在项目所在电脑打开侧边栏，点击工作区旁的「… → 设置为远程工作区」。另一台电脑在当前对话的工具菜单启用「远程工作区」后，可以让模型用 `list_remote_workspaces` 列出同一 Relay 账号下的其他已配对设备。离线设备和未开放工作区的设备也出现在列表中，工作区列表为空。只有在线且开放的工作区提供连接目标。两台电脑之间无需再次核对校验码。项目名称可以相同，列表里的 `target` 只对发起查询的对话和执行者有效。

使用支持加密读取的 Relay 和 Host 时，可以让模型连接列表中的工作区。控制端会显示设备名和工作区名，供你选择「拒绝」「允许一次」或「以后都允许」。连接后可读取目标工作区的文本文件、技能和专题记忆，Git 面板显示目标项目的当前分支和差异。在输入栏「权限与沙箱」菜单中可单独查看和修改目标工作区的执行环境。

在包含专题写入的 Host 或独立端上，`update_project_memory` 将专题保存到目标机的项目记忆目录。覆盖已有专题前，在当前连接内用 `recall_project_memory` 读取全文。若其他对话已更新专题，工具会提示重新读取。收到 `remote_outcome_unknown` 时，先读取目标专题确认内容。

在支持图片的模型中，使用 `view_image` 加目标工作区的相对路径查看项目图片。控制端按分块接收文件，核对整份内容的 SHA-256 后再附加给模型。工具卡从该份已接收的图片生成预览。单张图片上限为 10 MiB。支持视频输入的模型可以用 `view_video` 查看目标项目视频，单个视频上限为 50 MiB。视频卡片从控制端已校验的媒体副本播放。

要让新对话默认提供远程工具，在设置的「新对话默认启用的工具」中开启「远程工作区」。已有对话保留手动选择，管理员锁定的类别按管理员设置生效。

从状态栏的设备和工作区菜单选择「断开连接」，当前对话就会回到本机。要停止共享，在项目所在电脑选择「关闭远程工作区」。重新开放同一工作区后需重新连接，仍然有效的长期许可可以复用。在控制端「设置 → 系统 → 远程控制」可逐条撤销长期许可。手动断开、撤销许可或目标关闭共享时会请求回收关联的目标浏览器。

### 已接通的模型工具

A 为发起对话的 Host，B 为开放工作区的 Host 或独立 Runner。媒体和视觉分析按当前模型的能力提供。浏览器要求 B 使用带内置浏览器的桌面 Host 或已安装[无头浏览器组件](linux_browser.md)的 Linux Host Web。

| 工具 | 执行和数据位置 | 返回 A 的内容及显示 |
| --- | --- | --- |
| `list_remote_workspaces` | A 查询 Relay 的同账号设备目录 | 工具结果按设备列出名称、在线状态和可选工作区 |
| `connect_remote_workspace` | A 管理审批、绑定和对话，B 确认共享工作区 | A 返回连接结果、设备和工作区名称。`connection_state` 为 `new` 或 `resumed`，Git 面板随当前目标更新 |
| `read_file` | B 读取共享目录中的文件并登记已读版本 | A 的工具结果显示文本、命中窗口或指定行段 |
| `search_skills`、`read_skill` | B 搜索技能目录、读取技能正文 | A 的工具结果显示命中条目或正文 |
| `search_project_memory`、`recall_project_memory` | B 搜索或读取项目专题 | A 的工具结果显示专题条目或正文 |
| `update_project_memory` | B 写入目标项目的专题目录 | A 保存工具回执；写入结果未知时应回原目标核对 |
| `view_image`、`view_video` | B 分块读取原件，A 校验并登记媒体副本 | 支持该模态的模型收到副本，A 的工具卡引用同一份媒体 |
| `write_file`、`edit_file` | A 审批，B 修改项目文件并生成 `.diff` | A 保存校验后的 `.diff` 副本，设备与工作区显示在编辑摘要的文件列表中 |
| `create_skill` | A 审批，B 将指定目录归入自己的技能库 | A 收到归档结果，可用 `search_skills` 和 `read_skill` 查阅 |
| `save_webpage` | A 提取正文并审批，B 保存到指定路径 | A 收到保存结果和编辑摘要 |
| `vlm_analyze` | B 读取图片，A 调用已配置的视觉模型 | A 收到视觉分析文本 |
| `enter_worktree`、`exit_worktree` | A 审批并保存该对话的选择，B 创建、校验或退出共享目录内的工作树 | A 返回实际分支和共享目录相对路径。文件和 Git 视图跟随目标执行根 |
| 内置浏览器 | B 运行独立的隐藏 Chromium 标签。网页动作在 A 沿用审批，并在 B 复核站点 | 下载与截图原件留在 B。支持看图的 A 按已绑定的远程媒体通道取回本次生成的截图副本，随原工具调用返回。读取失败保留路径与错误 |

Git 概览和差异显示 B 上的仓库状态。编辑摘要读取 A 保存的修改留痕，数据不齐时显示「未完整显示」。已有文件须在当前连接内用 `read_file` 读取后再编辑。本机用户上传和 `@` 引用的附件留在 A。

自动审批和单次完全访问审核器可使用 `run_command` 只读取证。审核远程操作时，命令固定在 B 的共享目录或绑定工作树执行，提示词标明目标设备、工作区和相对执行目录，不回退 A。审核命令固定只读沙箱、受限网络（允许本地回环）、前台最多 60 秒，与主任务的完全访问设置隔离；设备、工作区、工作树或环境变更后旧审核失效。

### 远程浏览器和连接保留

在 A 的当前对话打开「浏览器」工具。B 以 `1280 × 800` 运行该连接独有的隐藏标签，A 仅显示工具结果。标签复用 B 桌面浏览器的 Cookie、缓存和站点存储，切换或销毁连接后仍可用。模型通过 `browser_use` 调用 24 个动作。支持浏览器的连接在开关关闭时保留相同声明，执行时复核绑定和开关。只读和计划模式禁止动作，审批模式按站点人工批准，自动审核模式交审核器，无限制模式免审批。普通动作可记住站点许可，许可按 Relay 和 B 的设备指纹保存，与 A 本机浏览器隔离。`evaluate` 和 `fill_saved_login` 在非无限制模式下每次重新审批，不复用站点许可。B 在操作前仍复核站点。保存的密码由 B 的浏览器填入页面，工具回执不会携带密码，也不会自动提交。打开 `file://` 地址时由 B 检查共享工作区路径，后续快照、刷新和历史导航仍会重新检查文件。

远程 file 页可加载同一共享范围内的外链 JS、CSS、图片、CSS/模块相对导入和延迟资源。B 逐个复用共享文件读取校验，拒绝越界、私密路径、运行数据、符号链接及多硬链接。HTTP 页面及 HTTP iframe 不继承 file 资源能力。页面动作审批仍按单文件区分。暂停或失联时停止提供新资源，恢复后继续；销毁或撤权时回收。实现与验证范围见 [内置浏览器](native_browser.md#astrion-remote-浏览器)。

模型调用 `connect_remote_workspace` 切换目标或用 `@disconnect` 返回本机时，`destroy_previous` 省略或为 `false` 会暂停旧连接的浏览器和主对话进程资源，保留 30 分钟。子智能体在原目标继续工作。设为 `true` 会请求销毁。`previous_resources` 可返回 `none`、`paused`、`destroyed` 或 `destroy_pending`。收到 `destroy_pending` 时，A 已切换执行目标，B 的销毁回执尚未收到，A 会在后台重试。

拥有浏览器或进程资源的活动连接定期向 B 续租。短暂的网络失败会重试，B 在 60 秒内没有收到联系后进入 30 分钟保留期。恢复要求控制设备、来源工作区和对话对应原连接，且 B 确认会话还存在。其他对话连接同一工作区时获得独立的浏览器标签，项目文件仍可共享。

远程工作树工具需要在创建对话时启用 Git worktree。切换后，B 校验实际 Git 登记和目录归属。退出将该对话返回 B 的共享目录并保留分支、工作树和文件。工作树选择可随对话暂停并恢复。状态栏在远程连接期间显示 B 的分支和差异。主智能体空闲时，可从分支菜单在 B 创建、进入或退出工作树。

### 远程命令、终端与子智能体

`run_command`、`terminal_session`、`terminal_input` 和 `terminal_snapshot` 在提供原生进程能力的目标 Host 或 Runner 执行。执行目录和网络权限来自连接。后台任务和终端面板读取目标连接的状态。`sleep` 的后台等待作用于目标命令，纯计时等待留在 A。后台完成通知写入 A 后才确认给 B。`modified_files` 的差异由 B 生成，A 校验并保存副本。

子智能体的模型请求、历史和待办保存在 A。项目工具在创建时绑定的目标执行，自己的进程和终端独立于父对话。父对话保留旧连接切走时，子智能体继续在原目标执行。手动断开或销毁该连接会停止相关工作，撤销许可会终结实例。

Linux Runner 需要安装 Astrion 原生沙箱辅助程序。Runner 仅在目标原生执行环境可用时公开命令能力。

### 工作区验证队列与背压

Host 和 Runner 的同一 `DeviceLink` 及其 clones 共用最多 6 个在途工作区验证。浏览器续租、释放和关标签先经过 1 个后台名额，再申请总名额。Host 首轮续租在 20 秒后开始，续租批次并发上限为 2，避免启动时与前台工具集中争抢。

Relay 对未完成验证分别设置上限：同来源与目标设备对 32、同来源 64、同目标 64、全局 512。心跳按入队时间返回最早 8 个请求，设备收到满批后立即继续拉取，单轮最多 8 批；撤销共享的队列项在满批时也会清理。验证仍受 24 秒等待预算及原身份、指纹和共享授权校验约束。

容量不足的 429 带 `Retry-After: 1` 和 `X-Astrion-Rejection: workspace-pre-admission`。客户端仅对带此标记的工作区验证最多重试 3 次，沿用原 nonce 和请求体；重复 nonce 返回 409，网络错误、5xx、超时与未知 429 不自动重放。旧 Relay 不提供标记时仍明确返回错误。本轮本地回归不代表线上 Relay 已部署，证据见 `test/2026-12-06_RemoteWindowsVerification/README.md`。

## 独立设备程序

下载对应系统的 CLI 包，解压后在该目录打开终端。用自己的 Relay 地址、设备名称和本机已有的项目目录替换示例值。执行 `pair` 后粘贴从 Relay 设备列表生成的配对码，核对 `status` 显示的指纹，并在 Relay 网页确认配对。

macOS 和 Linux 使用以下命令。

```sh
./astrion-remote pair https://relay.example.com build-host
./astrion-remote status
./astrion-remote share project /path/to/project
./astrion-remote run
```

Windows 使用 PowerShell。

```powershell
.\astrion-remote.exe pair https://relay.example.com build-host
.\astrion-remote.exe status
.\astrion-remote.exe share project 'C:\Projects\example'
.\astrion-remote.exe run
```

自行编译 CLI 时，从仓库根目录执行 `cargo build --locked --release --manifest-path backend-rust/Cargo.toml -p astrion-remote-device`。可执行文件生成在 `backend-rust/target/release/`。

`pair` 从标准输入读取一次性配对码。默认数据目录为用户目录下的 `.astrion/remote`，也可在子命令前传 `--data DIR`。`status` 显示本机指纹、已共享目录及两项本机策略。保持 `run` 运行，它每 12 秒发送一次心跳。执行 `unshare ID` 后，下次成功上报心跳时，Relay 会更新共享列表。`forget` 清除本机绑定、共享和授权记录。在 Relay 设备列表点击「撤销」会撤销服务器端的设备身份。

Relay 网页显示设备列表。同一账号的已确认设备可通过设备接口 `POST /device/directory` 查询其他在线设备的共享名称与标识。项目绝对路径保存在开放目录的电脑上。

`policy off off` 是初始值。第一个参数保存是否允许控制电脑切换到完全访问，第二个参数保存是否允许申请单条命令完全访问。手机操作已配对 Host 时沿用 Host 的权限和审批。

支持加密读取的独立端可以向已连接的 Host 提供工作区文本读取、搜索和按行抽取。保持 `run` 运行，控制端读取时使用相对于已开放目录的文件路径。支持 Git 查询的版本还可以显示分支和已跟踪文件的修改。独立端需要能运行 Git，并且开放的目录是仓库根目录或已登记的 Git 工作树根目录。

## 构建 Android 调试包

工程在 `android-remote/`，使用 JDK 17 或 21 和 Android SDK 35。执行 `./gradlew assembleDebug`（Windows 使用 `gradlew.bat assembleDebug`），APK 位于 `app/build/outputs/apk/debug/app-debug.apk`。调试包与商店发行版使用不同的签名。
