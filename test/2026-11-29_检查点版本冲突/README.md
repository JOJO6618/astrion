# 检查点版本冲突（UNIQUE constraint failed）

## 现象

Agent 任务在保存模型回复时突然失败，前端没有审批弹窗，对话停在上一条工具结果：

```
Runtime storage unavailable: UNIQUE constraint failed:
checkpoint_message_versions.conversation,
checkpoint_message_versions.seq,
checkpoint_message_versions.revision
```

本轮已生成的回复（对应一次正常完成的模型请求）随之丢失。

## 根因

1. `messages` 的写入是 UPSERT：`INSERT INTO messages ... ON CONFLICT(conversation,seq) DO UPDATE ...`
   （`backend-rust/src/conversation_db.rs::write_message`）。
2. `checkpoint_message_updated` / `checkpoint_message_deleted` 触发器靠
   `INSERT OR IGNORE` 实现「每个 revision 只保留第一次改写前的 preimage」。
3. **SQLite 在外层语句是 UPSERT 时，不会把触发器内 `OR IGNORE` 的冲突降级为忽略。**
   同一 revision 内第二次改写同一条消息，触发器再次插入同样的
   `(conversation, seq, revision)`，直接抛 UNIQUE。
4. `write()` / `persist()` 是原子事务，冲突等于整次保存失败 → 任务 failed。

对照实测：

| 外层语句 | 同一 revision 内二次改写同一条消息 | 结果 |
|---|---|---|
| 普通 `UPDATE` | 第 2、3 次 | 通过（`OR IGNORE` 生效） |
| `INSERT ... ON CONFLICT DO UPDATE` | 第 2 次 | 抛 UNIQUE |

## 改动

- `backend-rust/src/conversation_db/checkpoint_versions.sql`
  - 触发器去重改为显式 `NOT EXISTS`，不再依赖冲突解决策略；
  - 建表加 `IF NOT EXISTS`、触发器先 `DROP` 再建，文件变成可重复执行；
  - `PRAGMA user_version = 4`。
- `backend-rust/src/conversation_db.rs`
  - `connect()` 迁移目标版本 3 → 4，`2 | 3` 都重跑 checkpoint SQL，老库因此换成新触发器；
  - 新增 `3 => 重建` 路径（原先 `3 => ()` 不会重建）。
- `backend-rust/src/conversation_db/migration.rs`
  - 旧格式导入的版本上限 `0..=3` 放宽到 `0..=4`，否则升级后会被判为「不支持的对话数据库版本」。

## 测试

```bash
python3 -B -m unittest discover -s test/2026-11-29_检查点版本冲突 -v
```

测试直接读取生产 SQL 文件（`schema.sql`、`checkpoint_versions.sql`），覆盖：

- 同一 revision 内多次 UPSERT 同一条消息（核心回归）；
- preimage 语义不变（保留该 revision 第一次改写前的正文）；
- 普通 UPDATE 去重不回退；
- 删除后重插同一 seq；
- 新 revision 各自保留独立 preimage；
- SQL 文件幂等（升级依赖重跑它）；
- v3 旧库复现原故障，升级后换成新触发器并不再报错。

## 验证状态

- 上述测试：通过。
- Rust 编译校验：见本次提交说明。
- 未做：真实 Electron 桌面端实机验收（升级后老库首次打开会触发一次迁移）。
