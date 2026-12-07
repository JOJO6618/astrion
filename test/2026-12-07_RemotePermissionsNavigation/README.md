# Remote 权限、导航与登录续期验收记录

任务日期：2026-12-07

分支：`fix/remote-permissions-navigation`

范围：本任务工作树源码实现与隔离环境验证。未提交、合并、推送、部署或构建发行包。

## 六项需求与实现

| 用户确认范围 | 实现与对应文件 | 本轮验证 |
| --- | --- | --- |
| 远程浏览器审批对齐本机 | `runtime/remote_browser.rs` 按当前权限模式处理 BrowserAction；普通动作复用站点许可，敏感动作逐次按权限审核。站点许可按 Relay 和目标设备指纹隔离，同设备重连复用 | 浏览器权限 2 项；审批契约 21 项中的远程模式和 Binding 变更用例 |
| 远程沙箱设置面板对齐本地 | `RemoteEnvironmentSettings.vue` 复用本地菜单结构、说明、勾选、风险颜色与首次完全访问确认；direct 时禁用网络选项 | 实际 Vue 组件在 Chromium 的样式、移动边界、深浅色、确认取消/接受交互 |
| 自动审批与单次完全访问审核增加只读命令 | `approval/review.rs`、`runtime/review_evidence.rs`、`tools/shared_process.rs`；审核器工具只有 command/intent，固定前台、只读沙箱、受限网络、目标命令 60 秒。远程签名发送到目标共享根或绑定工作树，不回落控制端；冻结完整 Binding 并在取证和执行领取时核对 | 审批契约、实际 macOS 沙箱、本地 scope 变更、目标 cwd、真实 Git worktree、签名提权拒绝、审核回收不影响主任务 |
| 网页及手机 App 增加悬浮导航 | Relay viewer 的 `navigation.js`、`view.html`、`view.css` 提供可拖动球、返回设备列表、刷新当前页面。App 复用同一 viewer，无独立 Java 修改 | 390×844 Chromium 实际点击返回、刷新当前路径、拖动阈值、键盘操作 |
| 系统修复 URL 变化闪回连接页 | `frame.js` 虚拟 history 与 `browserLocation.ts` 统一 Host 路由读写；`view.js` 同文档导航保留 iframe，整页导航保留旧画面至新页面 mounted，失败保留原页面与 URL | 实际 opaque iframe 下 push/replace、前进后退和 state、hash、整页切换、503 失败、刷新；旧启动桥接 11 项 |
| 登录连续 30 天不用才过期 | Host 与 Relay 的已认证浏览器会话滑动续期，响应 Cookie 同步 Max-Age=2592000；Relay 设备心跳和静态资源不延长登录，过期或退出不能复活 | Host 认证 12 项；Relay 滑动续期 3 项及既有契约 21 项 |

范围说明：本次仅调整用户指出的远程浏览器审批，不扩大改动普通远程 `write_file` / `edit_file` 的审批路由。浏览器站点许可与登录有效期是两个独立概念。

## 已通过的测试

所有命令从任务工作树根目录执行。日志保存在本目录，通常被仓库的日志忽略规则排除。

| 检查 | 结果 | 日志 |
| --- | --- | --- |
| Headless `approval::` | 21 passed / 0 failed | `approval-tests.log` |
| 目标 `remote_review_tests` | 4 passed / 0 failed | `review-execution-tests.log` |
| Host `web_auth::` | 12 passed / 0 failed | `auth-tests.log` |
| 远程站点许可 `remote_consent_tests` | 2 passed / 0 failed | `browser-permissions-tests.log` |
| Relay 完整测试 | 3 单元 + 21 契约 passed / 0 failed；doc-tests 无测试 | `relay-tests.log` |
| 既有 Node 启动/导航桥接 | 11 passed / 0 failed | `bridge-tests.log` |
| 实际 Chromium opaque iframe 导航 | 8 组场景 passed，pageerror 为空 | `navigation-tests.log` |
| 实际 Vue 远程设置面板 | 7 组场景 passed | `panel-tests.log` |
| 最终 `cargo check`（Headless + Relay） | 通过 | `check.log` |
| `npm run build --silent` | 类型检查、样式检查、Vite 生产构建通过；有大 chunk 提示 | `build.log` |
| `git diff --check` | 无空白格式错误 | 终端回执 |

Rust 合计 63 项，Node 合计 11 项，另有两套真实 Chromium 脚本。首次完整认证回归发现旧断言仍要求 12 小时或完全没有 Set-Cookie；已更新到 30 天滑动续期，并继续断言票据重放返回 403、只能续现有 Cookie、目标 Host Cookie 不得透传。表内列出的是修正后的最终结果。早期探索日志 `remote-tests.log` 不代表最终结果。

最后只读复核还修正了取证后清理异常的结果丢失：远端已返回的命令结果会保留，回收确认最多等待 2 秒，失败附带 `cleanup_warning` 并由 Drop 再尝试取消。完整 Binding/scope 校验仍会拒绝已变更目标。本轮未做真实跨机断网注入；该异常分支为代码复核，正常回收及主任务不受影响已有实际目标进程测试。

### 复现命令

```sh
cargo check --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless -p astrion-relay
cargo test --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib approval:: -- --test-threads=2
cargo test --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib tools::shared_process::remote_review_tests -- --test-threads=2
cargo test --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib web_auth:: -- --test-threads=2
cargo test --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib runtime::remote_browser::remote_consent_tests -- --test-threads=2
cargo test --offline --manifest-path backend-rust/Cargo.toml -p astrion-relay
node --test test/2026-12-02_AstrionRemote_03/frame_startup.mjs test/2026-12-02_AstrionRemote_02/viewer_navigation.mjs
node test/2026-12-07_RemotePermissionsNavigation/browser_navigation.mjs
node test/2026-12-07_RemotePermissionsNavigation/panel_render.mjs
npm run build --silent
git diff --check
```

本机工具沙箱不能嵌套运行产品真实的 macOS sandbox-exec，也无法正常读取 Playwright Chromium 缓存；真实进程沙箱与 Chromium 测试通过单次完全访问执行测试进程。被测审核命令本身仍在产品只读沙箱内，已验证写文件被拒绝且文件不存在，没有移除或削弱沙箱。

截图：`sandbox-light.png`、`sandbox-dark.png`、`navigation-mobile.png`。

## 验证边界与更新条件

- 浏览器使用真实 Chromium 和生产 viewer/frame/navigation 代码，iframe 保留 opaque-origin 关键 CSP；Host 页面、账号、数据库和凭据使用合成夹具。
- 目标审核执行测试使用真实签名授权、临时目标目录和真实注册 Git worktree，验证的是执行归属、权限及回收。本轮没有通过真实两台电脑和生产 Relay 完成端到端网络验收。
- Windows、Linux 的实际进程隔离，以及真实 Android WebView 的触摸和界面表现，本轮未实机完整验收。App 方案复用同一 Relay 网页，但不能据此宣称 Android 实机已验收。
- 模型工具协议与多轮证据传递使用合成模型回执测试；没有宣称真实模型审核质量已验收。
- Host 密码登录会话仍保存在内存，Host 重启后需重新登录；30 天滑动期限不改变这一现有存储机制。桌面本机免密会话维持原有设计。
- “受限网络”沿用产品现有策略，仍允许 localhost；审核命令不继承目标 direct/full 权限。
- 改动目前仅在本任务工作树。生效需要更新 Host/控制端前端和 Relay，目标端只读取证还需要更新目标 Host/Runner；线上现有程序不会自动生效。
- 本记录证明列明的源码与隔离回归结果，不代表线上、发行包或所有系统平台已经完成验收。
