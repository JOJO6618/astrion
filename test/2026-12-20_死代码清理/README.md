# Astrion 死代码清理记录

2026-12-20。分支 `cleanup/dead-code-20261220`，基线 `c14aef0a52cbc84e5ef08c812b2a70f4152d4fb0`，即建树时本地记录的 `origin/main`。清理在独立工作树中执行。没有提交、合并、推送或发布。

## 范围和结论

[逐文件台账](inventory.tsv) 以基线 Git 树为全集。每行给出路径、对象短 ID、基线字节数、检查方式、处理决定及 Git 行数差。按“处理”筛选可定位 22 个删除文件和 66 个局部修改文件。原有文件共删除 4,317 行、增加 90 行，不包含本次新建的报告、台账和两份测试。清理的主要收益来自旧 Socket.IO 代码、未接入的 Vue 组件、监控动画旧方法和已替换的提示词。

| 范围 | 覆盖与边界 |
| --- | --- |
| 4,048 个受 Git 管理的文件 | 3,920 个文本文件参与内容扫描，127 个二进制文件按资源登记。`.env.example` 因权限限制只登记文件名。未跟踪文件、构建目录、其他工作树和用户运行数据不在清理范围内。 |
| 708 个 Rust 文件 | 全树声明与名称交叉检索，核对 `#[path]`、`include_str!`、测试模块与平台条件编译。用 Cargo 检查后端工作区。旧 Tauri、Windows 专用 crate、实验和测试夹具的独立 crate 未全部在原平台编译。 |
| 1,248 个 JS、TS、Vue 等脚本文件 | 使用 TypeScript 解析语法与导入，包含备份文件。对非 vendor 的 550 个 JS、CJS、MJS 文件补做 ESLint 作用域检查。247 个 Vue 文件逐个解析脚本和模板，并用实际构建图核对。 |
| 511 个 Python 文件 | 使用 Python 3.12 解析 AST 并检索符号。3.9 解析失败的三份 Office 校验器已由 3.12 复核。 |
| 其余文件 | 核查样式、资源路径、HTML、打包脚本、提示词模板、配置、文档与测试引用。检查 13 个 Shell 入口的语法，另查 Android 私有方法、Swift 函数、原生入口和 C 桥接。 |

这是逐文件自动扫描和候选逐项复核。保留只表示本轮未删，不保证每条分支都执行过。代码索引只作线索，存在无法解析的动态引用。导出、框架回调、直接打开的页面、实验入口以及从外部调用的 API，不能仅凭仓库内搜索结果决定删除。

## 删除账目

### Web 与打包

1. 旧 Socket.IO 模块 `static/src/composables/useLegacySocket.ts.backup` 已退出编译。删除它、仅由它调用的 `renderLatexInRealtime` 与计时器、未被本地引用的 `static/vendor/socket.io.min.js`，并从桌面 staging 移除其唯一文件所在的 `vendor` 目录。保留轮询、`renderMathBlocks` 和 `/terminal`。后者仍有后端路由，引用独立 CDN 脚本，未在本轮改写。仓库外直接访问 `/static/vendor/socket.io.min.js` 的消费者将无法再从此版本获取它。
2. 11 个组件没有挂载入口，Vite 清理前也没有加载它们。分别为 `ChatChoice`、`ActionSummary`、`AppendPayloadAction`、`ModifyDetailsAction`、`ModifySummaryAction`、`TextAction`、`ThinkingAction`、`FileNode`、`FocusPanel`、`ExperienceOnboarding` 和 `PillSwitch`。`FileNode` 的自递归不能构成入口。现有文件树类型、消息动作、聚焦状态、面板切换与通用开关继续保留。另删空文件 `app/methods/route.ts` 和 Asta 已撤下的 `headerEdge.ts`。实际路由实现仍在 `app/methods/ui/route.ts`。
3. `MonitorDirector.ts` 清理 18 个私有方法，包括未接入的 Python 输出与输入演示、旧终端聚焦与提示、二级菜单、旧文件夹关闭、编辑器逐行、记忆卡与待办渲染方法。连同 `pythonRunToken`、`latestMemoryScroll`、`thinkingBubblePhase`、`waitingBubbleBase`、`waitDigits`、`latestPythonExecutionId`、`terminalLastFocusedAt`、`secondaryMenu` 共 8 个字段和只写语句一并移除。核对了 `MonitorDriver`、`VirtualMonitorSurface`、`stores/monitor.ts` 和共用方法调用。Python 图标与窗口锚点、实际滚动、输入和气泡定时器仍在。
4. 清除旧配额格式化链、未使用的百分比函数、重复运行通知判断、无调用的测试重置函数和两个 TS 类型别名。保留现行订阅额度、下载速率及单位格式化。中英文各去掉 55 个随功能退出的词条，保留 `chatActions.loaderPoolEmpty`。正则回调保留位置参数 `_match`。
5. 删除 12 个未消费的 CSS 变量和 `sch-dialog-in` 关键帧，包括旧窗口关闭色、装饰色、媒体阴影、大图按钮、主题别名和 Quick 白色变量。`FileChips.vue` 动态拼出 `--file-kind-${file.kind}`，8 项颜色全保留。
6. 根包移除 `@types/html2canvas`、`html2canvas`、`@xterm/addon-fit`、`@xterm/addon-web-links`、`diff`、`enquirer`、`marked`、`sherpa-onnx`。锁文件少 14 个包，另有两个包仅切换为开发依赖。当前终端面板用 `xterm`，Markdown 用 unified。`@tiptap/suggestion` 是编辑器同伴依赖，保留。离线生成并验证锁文件时没有执行安装脚本。

### Rust 与模板

| 位置 | 证据与处理 |
| --- | --- |
| `chat_mode` | 删除私有 `read_topic`、`search`、`preferences_path` 和 `register_presentation`。现行工具使用 `tools.rs` 的记忆处理、个人配置服务和 `handoff/service.rs` 的身份管理。 |
| `conversation_db`、`runtime/store.rs` | 删除未调用的 `checkpoint_anchor` SQL、未构造的 `IndexRepair`、只在构造时保存的 `runtime_dir` 字段。仍使用局部路径建目录、开写锁、读附件密钥。 |
| 协议、工作树和路由 | 删除私有 `record_name`、`argument`、`Scope::local`、`CONNECTION_FIELDS`、`PERMISSIONS` 和 `EXECUTION`，清理编译器确认无用的导入与再导出。 |
| 只供测试 | `Store::finish`、`change_checked_root`、系统提示词模块的 `json!` 导入按 `cfg(test)` 保留。`invalidate_after_compression` 已有实际调用，仅移除过时 lint 豁免。 |
| `prompts` | 旧 `main_system.txt`、`main_system_vl.txt`、`agents_md_inject.txt`、`claude_md_inject.txt`、`memory_system.txt`、`native_browser.txt`、`preview_panel.txt` 已被 `main_agent/static.txt` 和 `main_agent/dynamic/` 内的视觉、规则、记忆、网页交付模板取代。对照 `runtime/system_prompt.rs`、`sections.rs` 和 Chat 的文件读取清单。未改活动提示词、旧冻结字段顺序及对话。历史方案中的旧文件名仅用于追溯。 |

**额外编译修正**　基线 `cargo check --workspace --all-targets` 在独立 Remote 报 12 处找不到 `project_git::path_for_git`。Remote 直接以 `#[path]` 挂载 `project_git/view.rs`，原来函数只从 Host 的 `mod.rs` 再导出。现在通过 `view.rs` 暴露同一函数，Host 继续从该处导出。函数实现、参数、执行权限和路径规则全未改变。这一项属于恢复全工作区编译的修正，可单独审核这两个文件。

### 桌面、CLI 和技能

- Electron 的 `window-all-closed` 监听本身阻止默认退出，已保留。原 `transitioning` 分支提前返回，另一分支也不执行任何操作。清除该状态、访问函数和生命周期中的两处写入。强制更新窗内部仍使用 `released` 区分策略放行和手动关闭。移除无调用的 `quickEnabled` 查询、两处导入和 `os` 导入。主窗口关窗常驻逻辑沿用定时任务上线后的实现。旧 Tauri 注入脚本只删未引用的 `tabCalls`，跨脚本用到的 `platform` 与 `synchronize` 保留。
- CLI 删除旧命令分组函数及其常量、未用的工作流空数组、类型导入和参数格式化函数无效形参。搜索继续使用 `cmd.group`，工作流面板仍用 `WorkflowMock` 类型。
- `agentskills/docx/scripts/comment.py` 移除 `_has_relationship`、`_has_content_type`。新增批注和回复直接由 `_ensure_comment_relationships`、`_ensure_comment_content_types` 一次遍历去重。核验原技能完整目录指纹已在历史内置名单内。未修改 `.agents/skills` 或已安装的用户副本。
- 测试改动包括去掉未用字段、导入和初始赋值，补齐字体夹具，更新旧桌面模拟依赖与退出断言。新增的 `desktop_policy.test.mjs` 用模拟窗口验证更新放行与用户关闭。`frontend_reachability.test.mjs` 使用 Vite 的实际导入图发现遗漏组件，不写产物。

## 有意保留

- `desktop/src-tauri` 的 Windows 捕获和键盘模块被 Electron 原生助手复用，旧浏览器也有历史探针。`cli/legacy-ink-src` 是明确保留的参考实现。两者没有整体删除。
- Asta 的 `SharedWorker`、独立启动页、Electron preload、HTML 直引脚本、纯类型模块、移动演示页及 `voice_test.html` 有独立加载方式。图标存在 glob 和动态命名，供应商图标可能由配置选择。
- `Diff::card` 在编辑归档编译单元报未使用，运行时留痕仍调用。`Setup.resources` 在 macOS 报未读取，Linux 与 Windows 安装器使用。Remote 单独编译的共享实现也存在此类差异。没有用统一的 lint 豁免掩盖这些告警。
- `clear_grants`、`blocks_background`、`with_evidence`、`with_price_identity` 等公开方法没有足够的仓库内引用证据，保留 API。158 条直接声明的固定 API 路径中有 27 条没有在选取的客户端源码中出现完整字符串，Asta 和 MCP 均存在分段拼接。没有据此删路由。
- 保留独立维护脚本、第三方 Impeccable 注入脚本的候选项、示例和历史测试快照。算法模板中的 `setup` 和 `draw` 由 p5 调用。脚本例子和测试夹具不以生产构建图判定生死。

## 验证与已知缺口

### 已验证

| 检查 | 结果 |
| --- | --- |
| `cargo check --workspace --all-targets --offline --locked --manifest-path backend-rust/Cargo.toml` | 通过。范围为当前 macOS 主机上的工作区目标。仍有条件编译、共享源码、可见性和弃用接口告警。 |
| 后端针对性串行测试 | 78 通过、0 失败、1 默认忽略。覆盖 Chat HTTP、预览、提示词迁移、工作树文件历史、会话库等。 |
| `npm ci --offline --ignore-scripts` 后重新构建 | 用精简清单在独立目录安装 551 个包，并以此依赖树干净执行 `npm run build`。主目录依赖未修改。构建成功，仍提示大块资源。桌面 staging 复制与清单文件存在性检查通过。 |
| 前后构建对照 | 六入口均在，清单各 144 项，去除依赖目录前缀和文件哈希差异后键集合一致。38 份 CSS 经 PostCSS 仅去除计划删除的变量与关键帧后相同。没有验收实际视觉效果。 |
| Web 与 CLI | `tsc --noEmit --noUnusedLocals --noUnusedParameters --allowUnreachableCode false` 两端通过。`esbuild` 校验项目内部依赖，Electron 主进程 87 个输入，CLI 29 个输入。 |
| Node 回归 | 14 份用例合计 71 通过、0 失败、1 项 Windows 盘符迁移在 macOS 跳过。覆盖本目录两项、程序坞与窗口截图目录的模拟启动和生命周期、Markdown 中文加粗、Chat 桌面回归、工作段速度、工作流审核证据、Asta Shader、WinCommit 响应体、RemotePayload、终端开关、隐藏消息和 Windows 原生迁移设置。 |
| Python 与脚本 | 退出闸门 11 项通过。合成 DOCX 目录新增一条批注和回复，验证两条记录及四个关系、四个内容类型均无重复。511 个 Python 文件 AST 通过，13 个 Shell 入口语法检查通过。 |
| 格式对照 | `npm run lint` 的 i18n 审计通过。ESLint 0 错误、1,551 条格式告警，仓库阈值为零，所以命令仍失败。使用同一 ESLint 配置将 29 个命中变更的文件按路径及告警内容与基线逐条比较，从 14 条减少至 6 条，未发现新增。`git diff --check` 通过。 |

针对性测试命令在仓库根执行。

```sh
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib -- chat_mode:: preview:: system_prompt:: sub_agents::history:: tests::legacy_skills runtime::modify_history:: mcp::registry:: conversation_db:: versioning::transaction:: web_assets::tests:: runtime::todos:: --test-threads=1
node --test test/2026-12-20_死代码清理/*.test.mjs
python3.11 -B -m unittest discover -s test/2026-10-07_桌面端更新安装退出闸门 -p 'test_*.py'
```

### 未通过或未覆盖

- `cargo test --workspace --locked --offline --manifest-path backend-rust/Cargo.toml --no-fail-fast -- --test-threads=4` 没有完整通过。真实终端用例在外层沙箱内长时间未退出。Host 库测试进程被定向停止后，Cargo 继续执行其他目标。Relay 集成测试 21 项和 Remote 设备库 19 项通过。独立 Remote 二进制的测试同样有进程相关失败与挂起。自动审批拒绝提前终止该 Remote 测试运行器，原命令设置了 1,800 秒超时。
- 排除两条阻塞的终端用例后，Host 库并发重跑得到 625 通过、15 失败、4 忽略。两条历史恢复用例在之后的串行测试中通过。部分 Dream、进程监管、文件授权与审核用例直接报告 `Operation not permitted`。旧 Python 夹具调用 Git 读取全局配置受拒。Dream 交接读报告、Asta 并发计数等断言仍待复核。不能将所有失败归因于沙箱或认定与本次清理无关。自动审批拒绝在沙箱外批量运行 22 条用例，未绕过限制。
- 真实 CLI 启动测试中，已有服务拒绝用例通过，首次启动复用和旧数据迁移两项失败，整组没有完整结束。隔离目录的日志显示两个测试服务已监听，正常退出信号发出后复核这两个 PID 均已退出。主目录实际服务没有参与测试。桌面真实启动未验收，模拟窗口、资源 staging 和入口测试不能替代该验收。
- 现有 `vue-tsc` 1.8.27 在 TypeScript 5.9.3 上启动时找不到 `supportedTSExtensions`，没有得到 Vue 全量类型检查结果。另用 Vue SFC 编译器解析所有 247 个基线组件，包含随后删除的 11 个，脚本和模板均通过。最终构建对 236 个保留组件做了可达性断言。
- 未进行 Windows、Linux、Intel Mac 或 Android 真机运行验证，未运行真实付费模型或发布流程。分支保留供审阅，尚不具备全量回归通过的结论。

全量命令最终在 1,800 秒超时，返回码 `-9`。记录停在 Remote 的 `worktree_exit_checks_live_shells_and_background_processes_in_own_conversation`。沙箱内 `ps` 返回 `Operation not permitted`，自动审批拒绝了超时后的沙箱外只读进程表检查。仅能确认后台命令终止，不能确认所有派生进程均已退出。

## 审阅与恢复

工作树内 `_experiments/audit/astrion-dead-code-c14aef0a.patch` 是另存的本地补丁，不随 Git 提交。它包含原有文件的修改、本文、台账和两项新测试。`git apply --cached --check` 在基线索引校验正向应用，`git apply --reverse --check` 在清理后的工作树校验反向应用。两条命令都不实际应用补丁。若以后继续修改工作树，请先重新校验并保护后续改动。
