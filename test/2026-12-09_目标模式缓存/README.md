# 目标模式固定历史与缓存前缀回归

原实现每个模型请求在历史副本末尾临时追加 `goal_prompt`，下一轮仅回填 assistant/tool，再把提醒追加到新末尾。相邻请求从旧提醒的位置开始不再连续。

本次删除该逐轮临时注入。开始和手动继续时把规则与本次输入一起持久保存，工具续轮和审核继续沿用原位置；修改目标沿用现有 `goal_update` 队列。压缩提交为活动或可继续的目标恢复一次规则，仍保留相同规则时不重复。冻结 system 不因目标规则改变。

主请求准备在同一 Runtime writer 锁内消费已接受的引导和读取目标版本，避免目标更新已保存但通知尚未送达时，把旧目标输出标记为新版本。

## 运行

```sh
cargo build --offline --locked --manifest-path backend-rust/Cargo.toml --bin astrion-headless
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib goal_edit_contract
node --test test/2026-12-09_目标模式缓存/goal_cache_e2e.test.mjs test/2026-12-08_目标模式编辑/goal_edit_e2e.test.mjs
```

E2E 使用 Node 24、隔离 Rust 服务与数据目录、本机 Chat Completions HTTP mock 和合成凭据。可用 `ASTRION_HEADLESS_BIN` 指定二进制。不会连接真实模型或真实用户数据。

## 覆盖

- 连续两个真实文件工具批次、审核 continue 和最终 done：每次请求只有一条目标规则，上一轮完整 messages 是下一轮不变前缀，工具定义不变。
- 后续普通任务从数据库恢复同一条规则，不追加规则；此场景仅检查规则自身的内容、位置和条数，不宣称完整请求 JSON 跨任务完全一致。既有历史投影会规范化空内容并移除内部 message_id，与本次删除临时目标提醒是两个不同问题。
- 取消后手动继续只新增一次规则；继续后的工具和审核续轮不重复新增，完整请求前缀保持不变。
- 运行中请求压缩：摘要真实提交，旧规则被压缩，仅恢复一条有效规则；压缩后工具与审核续轮完整保留前缀。
- 同跑原有 8 项目标编辑 E2E 与 4 项 Rust 目标版本契约，检查流式/工具/审核中编辑、取消、暂停、数据库失败回滚、队列满和重启恢复。

上述自动化验证请求结构和生命周期，不测量供应商实际缓存命中率。未打包、未替换正在运行的桌面应用。
