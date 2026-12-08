# 同一响应内交错思考回归

开发分支：`fix/interleaved-thinking-blocks`。本记录描述修复工作树源码与隔离构建的验收结果；提交和合并状态以 Git 记录为准。隔离验证没有安装或重启用户应用。

## 实现与覆盖

Agent 与 Chat 共用有序 thinking/text 块。实时、运行快照、历史恢复、停止保存使用同一块身份；摘要按 response、块 generation 与 revision 定位。Responses 协议输出独立保存，按原顺序及 phase 回放，工具参数使用已校验的 tool_calls。

- `blocks.rs`：后端块生命周期、延迟旧摘要、各块摘要装配、20,000 条事件环截断后的完整投影、部分回复、正文块收尾、工具插入顺序与引用清理一致性。
- `content_edit.rs`：整条正文编辑后保留块身份、交错思考和 Responses phase；插入、删除、跨块替换、空串及 Unicode 的拼接一致性。
- `responses.rs`：原生 item 身份与 output index、只提供 output_item.done 的有序保存、completed.output 去重、reasoning/message/function_call 顺序与工具参数回放。由原 `responses_contract` 挂载，旧 Python 夹具仍逐字段比较 Chat 载荷，新增显示元数据另行断言。
- `frontend.test.mjs`：直接转译运行当前 TypeScript 实现，测试块精确更新、旧摘要延迟与旧 revision、快照继续追加、show_html 拆卡收尾及稳定身份、实际 MinimalBlocks 分组函数和实际事件处理器。
- `interleaved.test.mjs`：启动当前工作树 Rust 二进制与临时数据目录，使用本机合成 SSE。覆盖 Chat Completions／Responses × Agent／Chat、R1→T1→R2→T2、T1→R→T2、快照身份、持久化、Chat 整条编辑与下次请求、原始 phase、public 出口不泄露 opaque、模型请求无 display_blocks、第二段思考／正文停止、真实断流重试清当前 attempt。单个测试包含多个模式组合。

全部请求只访问隔离回环 mock；不读取真实凭据或用户对话。测试结束关闭自建后端和 mock，并清理其临时目录。

## 命令

从本工作树根执行，使用本工作树二进制，不能拿主目录旧二进制代替：

```sh
cargo build --offline --locked --manifest-path backend-rust/Cargo.toml
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib runtime::content_blocks::tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib legacy::content_edit::tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib model::tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib runtime::thinking_auxiliary::tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib runtime::tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib web_status::tests
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --test responses_contract
node --test test/2026-12-08_交错思考/frontend.test.mjs test/2026-12-08_交错思考/interleaved.test.mjs test/2026-11-27_Rust思考实时显示/thinking_stream.test.mjs test/2026-11-24_Rust后端/responses_gateway_e2e.test.mjs
npm run build --silent
git diff --check
```

工作树的 node_modules 链接到主目录已有依赖；Rust target 属于本工作树。没有更改构建配置、依赖锁文件或冻结系统提示词。

## 实际验证结果

- Rust debug 二进制构建通过；存在仓库既有 unused/deprecated/dead-code 警告。
- 定向 Rust 单元测试通过：分块 4、编辑 2、模型 HTTP 10、辅助摘要 3、runtime 19、bootstrap／快照 4，共 42 项。
- Responses 契约 18 项通过（含本目录新增 3 项）。
- 最终 Node 批次 13 项全部通过：前端 6 项，交错流／原思考显示／原 Responses 工具续接端到端 7 项。真实断流重试包含现有的 10 秒等待，两种模式都清除了失败 attempt 的文本并更换块 ID。
- 前端正式 build 通过，包含 TypeScript、Stylelint、Vite；保留现有大 chunk 提示。
- 修改空白检查通过；Git 另报告环境中 `.env.example` 不可读取，不涉及本轮编辑。

完整库测试曾执行 `cargo test --lib`，在 120 秒超时前出现 12 项失败，因此**未通过全仓测试**。其中一个旧用例要求丢弃最终失败请求已收到的正文，现已按共享中断保存契约更新，并在 runtime 19 项中通过。其余失败没有全部作基线比对，不将它们统称为已有缺陷。

已单独确认的限制包括：Python 兼容夹具在 `git archive` 读取宿主 `.gitconfig` 时被沙箱拒绝；macOS 沙箱命令用例在启动嵌套沙箱时得到 `Operation not permitted`；旧账本用例的 8 秒终态等待短于当前模型重试的 10 秒间隔，单独运行仍超时。其他全库失败涉及进程、远端审核和提供商兼容夹具，没有借本次任务改动这些模块，也没有宣称它们已经通过。

本轮源码／隔离 HTTP 验证不等同于用户当前安装版已更新，未进行真实模型账号请求或安装版视觉验收。旧消息若只剩聚合 content/reasoning_content，无法还原当时已经丢失的交错边界；新消息使用 display_blocks 保留顺序。停止请求不保存未完成 opaque 协议项，保留全部已收到的可见内容。
