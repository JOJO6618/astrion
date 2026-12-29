# 测试现状与执行方式

对应 `AGENTS.md` §3。以下命令从仓库根目录执行，具体功能的隔离环境与夹具见对应测试目录的说明。

## 测试目录

- 新增测试放在 `test/YYYY-MM-DD_功能/`，同一日期与功能的独立批次采用 `_02`、`_03` 后缀。辅助文件放入同一个测试目录。已有测试目录不覆盖。
- 日期无法确认的存量测试放在 `test/历史测试_日期不明/`。移动测试时同步更新相对路径、辅助文件与运行说明。

## 现行入口

| 范围 | 命令或入口 |
| --- | --- |
| Rust 后端库 | `cargo test --locked --manifest-path backend-rust/Cargo.toml --lib` |
| Rust 单个机制 | 在同一命令后附模块或测试名过滤，并查阅 [Rust 后端回归目录](../../test/2026-11-24_Rust后端/) |
| Electron 与前端逻辑 | `node --test <对应目录的测试文件>`，例如 `node --test test/2026-10-04_快捷模式_02/quick_input_regions.test.mjs` |
| 前端产物 | `npm run build` |
| Flutter 手机应用 | 在 `mobile/` 运行 `flutter test --no-pub ../test/2026-12-27_MobileFrontend/` 等目录测试。完整命令及真实 HTTPS 联调见 [手机版验证](../../mobile/README.md) |
| CLI 类型 | `npm --prefix cli run typecheck`（或在 `cli/` 中运行 `./node_modules/.bin/tsc --noEmit`） |

修改 Chat、状态或任务等 Rust 接口时，跑受影响的库测试和对应 HTTP 合约回归。需要验证安装、窗口、权限或截图时，使用对应平台和测试目录记录的真实入口。实机结果按包、平台和验证日期记录。隔离回归使用合成数据及本机夹具，需真实提供商或凭据的用例由具体测试说明标出。

## 历史 Python 后端与测试工具

`test_server_refactor_smoke.py` 和 2026-10-04 的 Flask 对话压缩用例需要对应历史源码和依赖，可从迁移快照 `fb0a27032` 查阅。Python 仍用于部分 Rust HTTP 验证脚本、平台烟测和维护工具，按各自说明运行。使用 `unittest discover` 时指定具体测试目录，避免标准库 `test` 包遮蔽仓库的 `test/` 目录。`test_system_message.py` 依赖外部 `MOONSHOT_API_KEY` 与网络。
