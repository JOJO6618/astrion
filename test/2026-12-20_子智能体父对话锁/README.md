# 子智能体父对话锁回归

## 覆盖范围

`isolation.rs` 复用子智能体历史夹具，`worktrees.rs` 复用临时 Git 仓库。测试使用独立数据目录。可在仓库根目录运行以下命令。

```bash
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib -- sub_agents:: --test-threads=4
```

| 场景 | 核对内容 |
| --- | --- |
| 历史恢复 | 同库同父的其他注册表实例持锁时立即拒绝。不同父、不同库同 ID 持锁时可提交同一份恢复计划。 |
| 快照与归属 | 旧快照只写指定任务。重开后保留其他父的任务、引导和通知。同父兄弟的较新记录不回退。混入异父数据、盗用已有任务 ID 写上下文均被拒绝。 |
| 同时创建 | 空库两个父对话可同时登记同名实例，编号不同。同父大小写重名和最后一个容量名额都只允许一个创建成功。持有父 A 的锁时，父 B 可以续发并终结。 |
| 关机 | 两个父的工作任务均收到关闭信号，关机后首次出现的父不会启动工作任务。 |
| 问答与通知 | 两个父同时使用相同问题 ID，逆序回答仍各自送达。重复回答和重复确认不能误消费消息。 |
| 独立工作树 | 另一个父对话的子智能体无法进入仍由原实例占用的工作树，失败时保持自己的执行根。 |

## 原故障组合

```bash
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib -- --exact --test-threads=3 \
  sub_agents::execution::assistant_tests::asta_children_limit_running_requests_to_fifty_and_cancel_waiters \
  sub_agents::history::tests::child_history_batch_archives_each_parent_instruction_and_survives_rewrite_and_restart \
  sub_agents::history::tests::child_history_restores_only_the_expected_registry_generation
```

旧实现连续 3 轮均有两条回溯用例失败。重构后连续 5 轮共 15 项通过。Asta 等待者仍使用 1 秒轮次预算，峰值并发 50、累计请求 51，取消的等待者不发请求。此前全量测试中少一次请求的具体原因未被单独证实。

新增的首次并发创建测试曾发现两个数据库连接重复初始化 `child_number`。在 `BEGIN IMMEDIATE` 内查询 `sqlite_schema` 后，连续 25 轮通过。全库编号在准备工作目录前分配，后续创建失败允许出现空号。

## 2026-12-20 本机回归结果

macOS arm64，Rust 工作区并行度 4，Python 兼容夹具使用 Python 3.11。

```bash
export ASTRION_LEGACY_TEST_PYTHON="$(command -v python3.11)"
export ASTRION_CODEX_TEST_PYTHON="$(command -v python3.11)"
export ASTRION_STORAGE_STATS_PYTHON="$(command -v python3.11)"
cargo test --workspace --locked --offline --manifest-path backend-rust/Cargo.toml --no-fail-fast -- --test-threads=4
```

- 最终全量运行 802 项通过，0 失败，7 项默认忽略。其中 Host 库 659 项通过，含 39 项 `sub_agents::` 测试。
- 另跑 5 项 Host 原生及资源测试与 1 项 Python 存储兼容测试，全部通过。静态资源使用主目录既有构建，通过 `ASTRION_TEST_STATIC_ROOT` 指定。合计 808 项通过，余下 `src/providers.rs` 第 6 行为忽略的文档示例。
- 较早一轮全量测试在 `web_status_contract.rs` 第 504 行遇到长流式消息等待超时。最终全量通过后，按原 15 秒限制单独复跑两轮均通过，分别用时 10.14 秒和 8.39 秒。没有修改该测试和流式消息代码。
- `git diff --check` 与新增 Rust 文件 `rustfmt --check` 通过。未进行 Windows 或 Linux 原生平台验证。
