# 沙箱数据目录保护验收

> 本页保留首版安全包 `sUXxHH` 的历史结果。2026-12-19 起只登记当前实例实际使用的资料，取消对其他默认目录和整个 `.astrion` 的额外保护。当前规则和测试包见[实例隔离验收](../2026-12-19_实例隔离/README.md)。

本轮使用 2026-12-19 的 macOS arm64 本机构建。规则见[权限与沙箱](../../docs/agents_details/permission_and_sandbox.md)，签名应用和 ZIP 见[电脑操作自身保护验收](../2026-12-18_电脑操作自身保护/README.md)。

## 预期行为

设置 → 工作区 → 沙箱环境 → 允许智能体访问 Astrion 数据目录。新安装和旧配置缺少字段时均默认关闭。切换会写入配置，重启前的新旧沙箱沿用原值。切回当前生效值时重启提示消失。开启并重启后仍需满足原本的权限规则。Direct 与获批单次完全访问、原有专用工具的权限保持不变。

## 证据

| 范围 | 验证结果 |
| --- | --- |
| [策略](policy.rs) | 父目录与工作区授权、路径别名、只读内置能力、缺失挂载点、WSL 安排顺序及启动快照均通过。用真实 `sandbox-exec` 在临时目录内验证普通读写、列目录、删除、改名文件或父目录均不能取走受保护资料。普通工作区仍可写，项目记忆和 Asta 档案保持原有可写能力，Asta 对 Dream 批次只读，Dream 只读指定批次。 |
| [原生文件与附件](files.rs) | 真实任务与附件授权下无法读写临时配置文件，命令附件集合中不含该文件。主、子可读当前项目记忆，其他项目记忆拒绝。另测 Direct 不附加额外限制。 |
| [设置接口](settings.rs) | 通过 Axum 路由验证缺省值、严格参数、保存与生效值分离、撤回开关、重建运行时后两方向生效及保留路径授权。 |
| [前端开关](settings.test.mjs) | 编译真实 Vue 组件并用模拟请求验证中英文、失败重试、防重复提交、刷新顺序和卸载后的过期响应，4 项通过。新增组件的模板类型诊断为 0。 |
| [Linux 协议](linux.rs) | 独立助手通过 `x86_64-unknown-linux-gnu` 交叉编译检查。协议 6 项通过，含空叠层省略字段、旧版严格请求拒收新字段、非法遮蔽与附件冲突。 |
| Rust 关联回归 | Host 179 项与单独复跑的 Asta 50 并发队列 1 项均通过，含真实命令、后台任务和持久终端。独立 Runner 13 项常规回归和 1 项实际 Seatbelt 测试通过。 |

macOS 不支持在已有沙箱内再启用本组原生 Seatbelt 测试，最终结果来自宿主前台复跑。Dream 旧用例已改为区分明确禁止和额外授权，工作树测试改用独立的部署配置子目录。Asta 的队列用例在并发运行时有过 50 与预期 51 的差异，保留原断言单独复跑通过。

## 复跑

在工作树根目录运行。原生用例使用临时夹具，在支持 Seatbelt 的 macOS 宿主直接运行。

```sh
cargo test --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib -- data_protection_tests --include-ignored
cargo test --locked --manifest-path backend-rust/Cargo.toml -p astrion-remote-device --bin astrion-remote -- data_protection_tests tools::shared_read --include-ignored
cargo test --locked --manifest-path backend-rust/Cargo.toml -p astrion-linux-sandbox --test linux_sandbox_protocol
cargo check --locked --manifest-path backend-rust/Cargo.toml -p astrion-linux-sandbox --target x86_64-unknown-linux-gnu
node --test test/2026-12-18_沙箱数据保护/settings.test.mjs
```

## 验证边界

Linux 和 Windows 完整 Host 的交叉检查在 `ring` 依赖处因缺少两套交叉 C 编译器而中止。未在 Linux 或 Windows WSL 进行真实挂载，未升级系统助手。Linux 权限覆盖保护根时需更新旧助手。Linux 与 WSL 对用户主目录直属 `.astrion` 整体遮蔽，无法安全遮蔽的独立缺失目标会拒绝重叠挂载。普通项目中的 `.astrion` 不按名字拦截。

`WorkspaceTab.vue` 的 6 个既有复选框各有 2 条模板类型诊断，`ca0bda72` 与当前页面的 12 条代码、消息一致。设置页 ESLint 无错误，`settingsNav.ts` 旧 Dream 条目有 1 条格式警告。Vite 有大分块提示。界面观感和真实应用重启由用户手动验收。
