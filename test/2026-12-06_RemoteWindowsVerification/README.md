# Astrion Remote：Windows 复验、本地对照与源码修复

日期：2026-12-06。任务分支：`fix/remote-windows-regressions`，基线 `feat/astrion-remote` 的 `6a020d82e5a671c37cd10d4706058d5e97412273`。完成下述修复和验收后，用户另行授权提交并仅推送当前分支至私有远程 origin，由用户在 Windows 构建新版后通知复验。不合并 main、不推送公开远程、不发布或部署生产 Relay，也不重启用户正在使用的 Astrion。

## 结论与验收范围

修改前确实没有全部修好。Windows 正在运行的程序复现了三类下载零字节中断、WSL Git 盘符指针错误、文件页动作审批失败及 Relay 429。限写子智能体的创建请求在工作树参数校验处被拒，没有执行到文件读取。

本轮修复集中在下载目录、单文件审批、Responses 可选联合参数、工作树 Git 指针及 Relay 验证队列。Mac 本地工具与隔离回归通过不等于 Windows 新版程序验收通过。Windows 程序没有更新，线上 Relay 没有部署。各项确切证据如下。

## 修改前 Windows 实测

目标：设备 `win`，工作区 `agent-Specialization`，根目录 `E:\astrion\agent-Specialization`，WSL 为 `/mnt/e/astrion/agent-Specialization`。源码 HEAD 为 `4b6e9adf`；没有取得当前运行包的 commit/build ID，不能用源码 HEAD 代表运行包版本。

| 项目 | 实测结果 |
| --- | --- |
| data 下载 | `astrion-win-data-20261206-evening.txt`，0/30 字节，interrupted，path=null |
| blob 下载 | `astrion-win-blob-20261206-evening.txt`，0/30 字节，interrupted，path=null |
| HTTPS 下载 | `astrion-win-http-20261206-evening.json`，0/187 字节，interrupted，path=null |
| 文件页打开 | `file:///E:/.../probe.html` 成功，标题 `Astrion Windows remote fixture` |
| 文件页点击 | `remote_browser_unavailable`，原文「无法确认目标标签的站点。」；此时尚未触发下载 |
| WSL Git | 只读 `git -C <旧树> branch --show-current` 返回 128，WSL 将 `.git` 内的 `E:/...` 拼到检出目录后当作相对路径 |
| Relay | 连接后并行 read_file / run_command / browser_tabs 时，read_file 返回 `Relay returned 429 Too Many Requests` |
| 限写子智能体 | `working_dir_write + worktree:follow` 在创建前被权限校验拒绝；本轮没有成功创建远端探针实例 |

Windows 下载 ID：data `1c27749d-1578-46ea-ab8e-d51ab4a6a141`，blob `0e814a48-30bd-4521-9882-e7e462f64ffd`，HTTPS `5c5af58c-92ec-4d86-b341-40b2dadebccd`。下载目录无 evening 成品，只有空 staging。Windows 实测报告已写入目标工作区 `test/2026-12-06_RemoteWindowsVerification/REPORT.md`，该文件不在本地任务树。

本轮未重新进入 Windows 旧工作树，未改其 `.git`，未删除 Windows 残留，也未改真实浏览器 Cookie/资料或常驻记忆。

## Mac 本地浏览器工具对照

在本对话真实 browser 工具上，以相同的 data/blob/HTTPS 方式下载，三类均为 completed，并实际读取成品核对：

| 文件 | 实际字节 | 内容核对 |
| --- | ---: | --- |
| `astrion-mac-data-20261206.txt` | 30 | `Windows data download verified` |
| `astrion-mac-blob-20261206.txt` | 30 | `Windows blob download verified` |
| `astrion-mac-http-20261206.json` | 179 | JSON 中附件名、Content-Length=179、astrion_probe=20261206 正确 |

成品位于本任务树 `.astrion/browser_downloads/`。这直接说明下载能力并非在所有平台失效，但单凭本地对照不能区分 Windows 平台缺陷和远程链路缺陷。

## 原因与修复

### 1. Windows 下载保存目录：重点疑似根因

Rust canonicalize 会返回 `\\?\E:\...`，远程下载目录原样传给 Electron；Node 文件系统可以处理该拼法，Chromium 下载接口需要普通盘符／UNC 拼法。三类下载都在首字节前中断，与保存路径问题一致，但尚无新 Windows 程序的对照证据，因此当前结论为高度怀疑，不能宣称已确证或已在 Windows 修复。

`downloadDestination.js::chromiumDownloadPath` 在 Chromium 接收前转换盘符和 UNC 扩展前缀，`features.js` 同时使用转换后的目录创建 staging、设置保存路径和发布成品。保留同名不覆盖、staging 清理及完整临时成品保留逻辑；没有关闭 Chromium 沙箱或 webSecurity。

### 2. 文件页动作审批：已确认根因

`BrowserAI.site` 原来只用 HTTP(S) 的 siteOf，file 页面返回空站点。现在审批预检和 guardSite 都复核当次 file_urls，并用去 query/hash 后的单文件 URL 作为审批标识；批准一个文件不放行其他文件。真实 Electron 回归包含单文件标识、正确输入、其他文件审批拒绝及缺少当次授权拒绝。

### 3. 可选 worktree 参数：已确认 Schema 缺陷

Responses 将可选参数转换为 nullable 时漏了只有 anyOf/oneOf 的字段，导致 worktree 无法以 null 表达省略。现在可选联合增加 null 分支，并由 sanitize_tool_arguments 删除可选 null；required 联合不放宽，已有 null 不重复。

没有放宽 working_dir_write 显式 follow 的权限校验。正确调用为省略或传 null，沿用 working_dir 语义。当前对话冻结的工具签名不会因源码修改即时更新。

### 4. WSL Git 指针：已确认根因

Windows 原生 Git 写入 `.git` 的 `gitdir: E:/...` 被 WSL 当作相对路径。新建托管工作树改为相对前向指针并使用 `/`，保留原生 backlink，不启用新 Git 扩展。旧树仅在写权限的显式进入中迁移；readonly、plan、面板查询及 bootstrap 不写指针。公共目录在工作区外或其他卷时保留旧行为。写入使用 no-follow 文件句柄并拒绝多硬链接。

### 5. Relay 429：已确认容量冲突路径，现场占槽来源未完全取证

前台工具与后台续租、Git/终端轮询、释放任务共用 `/device/workspace/verify`。旧 Relay 同 source 或同 device 合计仅 8 个未完成请求，单个等待可达 24 秒。三个前台工具本身未达到 8，不能凭空点名是哪几个后台任务占满；源码确认它们确实共用此队列。

修复为 DeviceLink clones 共用 6 个在途名额；续租／释放／关标签先拿 1 个后台名额再拿总名额；首轮续租延后 20 秒，批次并发降为 2。Relay 上限为 pair32/source64/device64/global512，按入队时间返回最早 8 个，设备满批后立即续拉，最多 8 批。队列锁外查询 registry；满批后继续清理撤权项。

容量拒绝的 429 带 Retry-After:1 和 X-Astrion-Rejection:workspace-pre-admission。客户端仅对此种工作区验证重试，最多 3 次，沿用原 nonce/body。重复 nonce 返回 409；网络错误、超时、5xx 和未知 429 不自动重放。proof 非403失败不再静默忽略。

## 已完成的验证

| 验证 | 结果 | 证据（本目录） |
| --- | --- | --- |
| Node 路径转换 | 2 passed，0 failed | `download_paths.mjs` |
| 真实 Electron | 59 passed，0 failed | `electron-evidence/results.json`、`shot.png` |
| 工作树精准回归 | 7 passed，0 failed | `worktree-final.log` |
| Responses 联合 Schema | 2 passed，0 failed | `schema-final.log` |
| Responses 协议契约 | 15 passed，0 failed | `responses-tests.log` |
| remote-device lib | 19 passed，0 failed，含4项重试验证 | `device-tests.log` |
| Relay 契约 | 21 passed，0 failed | `relay-tests.log` |
| 最后补充 Relay burst/撤权断言 | 1 passed，0 failed | `relay-burst-revocation.log` |
| Host / Relay / Runner 调试构建 | 成功 | `build-final.log`；最后 Relay 构建 `relay-build-final.log` |
| 双 Host 子智能体实链 | PASS | `two-host-children-evidence.txt`、`two-host-children-final.log` |
| 双 Host + 真实 Electron 浏览器实链 | PASS，含file输入和三类下载 | `two-host-browser-evidence.txt`、`two-host-browser-final.log` |

双 Host 浏览器验收使用 Mac 上两个真实 Rust Host、loopback TLS Relay、生产 Electron 控制器和合成 SSE 模型。文件页输入经过 A 审批，在 B 执行；data/blob/HTTP 三下载均 completed，成品内容分别为 `Remote data download\n`、`Remote blob download\n`、`Remote HTTP download\n`，每份21字节，仅落在 B。同时覆盖确认对话框、脚本与合成保存登录的逐次审批、截图只落 B、文件导航和越界阻断、共享合成 Cookie、父连接暂停恢复、其他对话独立标签、销毁重连，以及 Relay 暂停时 destroy_pending、恢复后补送。`fake_model_errors=0`。浏览器专用夹具沿用既有 `HOST_SANDBOX_ENABLED=0`；此结果覆盖浏览器路径校验和审批，不宣称命令原生沙箱在该轮被验证。日志中的 proxy BrokenPipe/RemoteDisconnected 出现在故意中断 Relay 及进程回收阶段，该故障恢复流程已通过，不作为生产环境故障证据。

双 Host 子验收使用两个真实 Rust Host、loopback TLS Relay 和合成 SSE 模型，Mac 原生沙箱开启：验证 B 技能归档、网页保存和图片字节路由，A 上工作流转换，以及两个 working_dir_write 子读取 `/workspace/child-root.txt`、写各自目录、命令 cwd、父连接暂停后固定 B、撤销许可后终结。`fake_model_errors=0`。

真实 Electron 使用隔离 userData/sessionData。其 Windows 测试下载目录通过 path.toNamespacedPath 构造，从而在 Windows 原生运行夹具时覆盖相应路径；Mac 上该函数不制造 Windows 环境。

上述本地工具和完整远程链路对照都通过，可以排除「所有平台的下载能力已坏」及「远程链路在所有平台都无法下载」这两种泛化结论；仍不能排除 Windows 专属的其他原因。

## 复现命令

从仓库根运行，Rust 使用已安装依赖的离线锁定模式：

```sh
node --test test/2026-12-06_RemoteWindowsVerification/download_paths.mjs
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib 'worktree::tests'
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib remote_windows_schema_tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --test responses_contract
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-remote-device --lib
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-relay --test relay_contract
cargo build --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless -p astrion-relay -p astrion-remote-device --bins
ASTRION_BROWSER_HARNESS_OUTPUT=test/2026-12-06_RemoteWindowsVerification/electron-evidence desktop-electron/node_modules/.bin/electron test/2026-11-09_AI浏览器工具/electron_harness.mjs
python3 -B -u test/2026-12-02_AstrionRemote/two_host_knowledge_routing_e2e.py --children --evidence test/2026-12-06_RemoteWindowsVerification/two-host-children-evidence.txt
python3 -B -u test/2026-12-02_AstrionRemote/two_host_knowledge_routing_e2e.py --browser --evidence test/2026-12-06_RemoteWindowsVerification/two-host-browser-evidence.txt
```

## 失败记录与边界

- 初次宽泛 `cargo test --lib worktree` 包含无关进程活动测试，后台命令超时被终止；不能记作通过。随后精准 `worktree::tests` 7 项通过。
- 双 Host 子／浏览器首轮均卡在夹具路径断言：Cargo target 软链路径与 Host canonical 路径不同。已统一临时根 `.resolve()`；首轮失败日志保留为 `two-host-children.log` 与 `two-host-browser.log`，不计通过。
- 某次命令回执出现「命令改动存档失败 (Invalid versioning storage file)」。测试本身通过，产物归档层成功未获确认。
- 尚未在新 Windows 后端/Electron 中验收三下载、file动作、真实 WSL Git 及限写子读取。旧 Windows 程序仍会保留旧行为，不能靠重新调用旧程序验证源码补丁。
- 线上 Relay 未升级；A/B 的客户端限流与排空也需要新后端运行。现有 Mac 应用未重启，源码回归在隔离进程中进行。
- 历史“52/52”只表示工具接入数量，不表示所有工具均端到端通过。跨平台与全功能验收不得由本报告局部通过推导。

## Windows 后续复验条件

在 Windows 原生 x64 环境应用同一源码变更，用 `node desktop-electron/scripts/build_windows.mjs --dir` 构建，不经 WSL 执行 Windows 二进制。先核对 `output/windows-electron/build-receipt.json` 的 build ID、backend 和 executable SHA-256，再在用户授权的测试程序中执行三下载及file页输入，确认 completed、字节和成品一致。

工作树复验需用户重新允许进入/创建操作后再做，不自动重入旧树。WSL 检查新 `.git` 为相对路径且 branch/status 正常；旧树迁移另验只读/计划不改、写权限显式切换才改。子智能体使用 worktree=null/省略，核对共享根读取和子目录写边界。生产 Relay 部署与正在使用的应用替换/重启需要另行授权。

## 源码补丁交付

`output/remote-windows-fixes-20261206.patch` 包含本轮产品代码、契约文档、新增回归代码和简短通过证据，不包含构建二进制、下载成品、浏览器资料、依赖软链或截图。基线如上；在对应源码分支先执行 `git apply --check <补丁路径>`，检查无冲突后再应用。应用补丁不等于替换运行程序或完成跨平台验收。

本地 Cargo target 和 Electron node_modules 软链仅用于复用依赖和隔离测试，保留在本任务树，不纳入补丁。工具的 modified_files 只接受无链接的普通文件，因此清理软链的命令在执行前被拒，未删除或改动实际构建目录。`git diff --check` 通过；报告中明确保留失败/超时和平台边界，不将其计为通过。
