# 远程 file 外链资源修复与 Windows 工作树补测

任务日期：2026-12-06～07。当前分支 `fix/remote-windows-regressions`，基于已推送的 `30d9f6c2`。本目录记录本次新增源码与回归；尚未提交或推送，未替换正在运行的 Mac/Windows 应用。

## 修复与同步范围

原来的 Electron file 请求钩子将 JS、CSS、图片也按主文档的精确 URL 清单检查，正常相对资源因此被拒绝。

现由 B 的浏览器会话创建回环资源服务。主文档导航和动作维持单文件检查，子资源逐个复用注册共享根的 `read_file` 文件句柄和隐私检查，通过已检查句柄读取。资源 URL 保留目录层级，支持 query、中文空格路径、CSS 相对导入/图片、模块相对导入和延迟脚本。HTTP 页面和 HTTP iframe 不能使用 file 资源能力。保持 Chromium 的 sandbox、webSecurity 和可信桥边界。

资源上限沿用 100 MiB；四路并发读取，其余排队。资源读取本身不续租，活动连接的每 20 秒 keepalive 续租。暂停或 60 秒失联后拒绝读取，恢复后可继续；销毁、撤权、关闭连接标签、已验证文件清单清空时停止服务。

按用户指示同步 main 的 `0d0d406c6481f613cd0b583a400422d3d2f450a5`。`worktree/tools.rs` 与 main 逐字节一致；分支解析、原有两项测试、AGENTS、工作树文档和主子提示词使用该提交原补丁。当前分支已有模块拆分，因此将 main 原 `mod.rs` 的进入行为接到 `core.rs`，继续调用现有可写指针迁移，并在远程“分支＋目录”入口保留共享范围校验。没有另留一套进入实现。

## 已通过

| 验证 | 结果 | 证据 |
| --- | --- | --- |
| Rust 文件资源与浏览器会话 | 4 passed | `rust-final.log` |
| 真实 Electron 外链专项 | 7 passed | `electron-results.json`、`electron.log` |
| 既有 Electron 浏览器回归 | 59 passed，0 failed | `existing-electron/results.json`、`existing-electron.log` |
| 两个真实 Rust Host＋真实 Electron＋loopback TLS Relay | PASS | `two-host-evidence.txt`、`two-host-final.log` |
| 同步 main 后的工作树回归 | 10 passed | `worktree-final.log` |
| Windows 原生产品创建＋WSL Git 实读、退出 | PASS（范围见回执） | `WINDOWS-WORKTREE.md` |

Rust 专项包含资源 MIME、query、中文空格、普通文件读取；私密路径、运行数据目录、范围外文件、符号链接、硬链接、目录拒绝，以及暂停/恢复、失联和销毁失效。

Electron 专项验证经典 JS、CSS 与相对 import、CSS 图片、模块相对 import、工具返回后的延迟脚本、HTTP iframe 和 HTTP 页的阻断。完整双 Host 验证 B 上自然加载外链并产生页面标记，外链脚本构建 blob URL，data/blob/HTTP 下载均留在 B；原越界图片阻断、单文件动作审批、暂停恢复、销毁重连和 Relay 暂停后的待销毁补送同时通过，`fake_model_errors=0`。

双 Host 的 `--browser` 夹具使用独立临时 data/profile、合成账户与模型，并显式设置 `HOST_SANDBOX_ENABLED=0`。它验证浏览器和远程协议，不作为命令原生沙箱的验收。工作树十项包含 main 的分支/路径/匹配组合及 detached 回归，以及新增远程组合入口的范围检查和相对 Git 指针检查。

## 命令

```sh
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib remote_host::browser -- --nocapture
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib 'worktree::tests' -- --nocapture
desktop-electron/node_modules/.bin/electron test/2026-12-06_RemoteFileResources/electron_resources.mjs
ASTRION_BROWSER_HARNESS_OUTPUT=test/2026-12-06_RemoteFileResources/existing-electron desktop-electron/node_modules/.bin/electron test/2026-11-09_AI浏览器工具/electron_harness.mjs
python3 -B -u test/2026-12-06_RemoteFileResources/two_host_resources_e2e.py --browser --evidence test/2026-12-06_RemoteFileResources/two-host-evidence.txt
```

Electron 在命令沙箱中启动 SIGABRT，使用单次完全访问运行隔离夹具后通过。完整双 Host 实测耗时约十分钟，后台命令预算设置为 1200 秒。最初误设 120 秒的截断不计通过。另一轮因夹具只检查末次差异快照而断言失败，已经改为检查整组回执并重新跑完整链路；最终结果以 `two-host-final.log` 为准。

## Windows 与运行版本边界

Windows 新树的 `.git` 已实读为相对指针，原生 backlink 仍为 `E:/...`；WSL Git 2.47.3 正确读取分支、HEAD、状态和差异。测试新增树与分支保留，没有进入或改写旧树，没有更改共享配置。

Windows 重新进入仍未验收通过：当时控制端与 B 的程序未包含这次同步的 main 修复，模型工具定义也仍沿用本会话冻结版本。源码同步不会热替换它们。旧指针迁移和只读/plan 不迁移只在本地模块回归通过，不冒称 Windows 实测。

Windows `verify_windows_native.ps1` 只准备了针对新树的原生 Git 核验脚本，尚未执行。新外链资源功能需要 B 同时更新 Rust Host 与 Electron，Windows 当前运行包未包含本次新增修复；Relay 不需要再改。没有重启用户正在使用的应用。

完整双 Host 的 Host 构建在 main 同步前完成；main 同步和远程接线另以十项定向回归验证。最终合并源码的构建回执另见 `build-final.log`。

## 交付

源码、测试和文档保留在当前工作树。`backend-rust/target` 是先前的依赖复用软链，未纳入补丁；本次未清理它，也未把构建产物当作源码提交。新补丁生成后提供单独下载链接，适用于 `30d9f6c2` 基线。先前 Relay 上线和旧源码推送的完成状态不因本次改动改变。

最终同步源码的 Rust Host 构建已通过（`build-final.log`，23.30 秒）；JS 语法检查及 `git diff --check` 均通过。AGENTS.md 为 48,055 字符，未超过 50,000 字符上限。交付补丁为 `output/remote-file-resources-and-main-enter-20261207.patch`，校验记录为同名 `.json`。
