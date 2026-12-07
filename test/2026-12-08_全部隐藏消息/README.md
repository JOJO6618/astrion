# 全部隐藏消息回归

`compact_message_display=hide_all` 为新默认值，已保存的旧选项继续保留。

```bash
node --test test/2026-12-08_全部隐藏消息/display.test.cjs test/2026-10-06_消息显示与工具轮播_02/merge.test.cjs test/2026-11-30_Rust工作段速度/display.test.cjs
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib compact_display_tests
npm run build
```

覆盖：

- 仅保留用户输入／历史提前输入／引导，兼容旧来源字段与无来源的普通用户输入。
- 多智能体通信无显示豁免；未知系统来源同样隐藏，原始隐藏附件通知仍隐藏。
- Agent 与 Chat 共用过滤；包括 `starts_work=true` 的隐藏消息，均不切断连续助手步骤，极简摘要和堆叠块合并。
- 用户输入、引导和助手正文保留边界；切回旧选项恢复原来的显示与分组，不改原始消息。
- 前端默认值、四个选项的加载／保存调度／缓存，以及后端默认值与配置清洗往返。
- 既有引用、虚拟列表标识、流式状态与工作段速度行为。

自动化只验证消息投影、分组和配置逻辑；实际界面效果由用户验收。
