-- Checkpoint preimages keep the first body each message had inside a revision.
-- The archive survives conversation deletion because restored copies can share it.
--
-- 去重必须用显式 NOT EXISTS，不能依赖 INSERT OR IGNORE：当外层写入是
-- INSERT ... ON CONFLICT DO UPDATE（conversation_db.rs 的 write_message）时，
-- SQLite 不会把触发器内 OR IGNORE 的冲突降级为忽略，同一 revision 内第二次改写
-- 同一条消息会直接抛 UNIQUE constraint failed，导致整次保存失败。
--
-- 本文件必须可重复执行：升级路径就是重跑它来替换旧触发器，所以建表用
-- IF NOT EXISTS，触发器先删除再创建。
CREATE TABLE IF NOT EXISTS checkpoint_revisions (
    conversation TEXT PRIMARY KEY NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS checkpoint_message_versions (
    conversation TEXT NOT NULL,
    seq INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (conversation, seq, revision)
) WITHOUT ROWID;

DROP TRIGGER IF EXISTS checkpoint_message_updated;
DROP TRIGGER IF EXISTS checkpoint_message_deleted;

CREATE TRIGGER checkpoint_message_updated BEFORE UPDATE OF body ON messages
WHEN OLD.body <> NEW.body
BEGIN
    INSERT INTO checkpoint_message_versions (conversation, seq, revision, body)
        SELECT OLD.conversation, OLD.seq, r.revision, OLD.body
        FROM checkpoint_revisions AS r
        WHERE r.conversation = OLD.conversation
          AND NOT EXISTS (
              SELECT 1 FROM checkpoint_message_versions AS v
              WHERE v.conversation = OLD.conversation
                AND v.seq = OLD.seq
                AND v.revision = r.revision
          );
END;

CREATE TRIGGER checkpoint_message_deleted BEFORE DELETE ON messages
BEGIN
    INSERT INTO checkpoint_message_versions (conversation, seq, revision, body)
        SELECT OLD.conversation, OLD.seq, r.revision, OLD.body
        FROM checkpoint_revisions AS r
        WHERE r.conversation = OLD.conversation
          AND NOT EXISTS (
              SELECT 1 FROM checkpoint_message_versions AS v
              WHERE v.conversation = OLD.conversation
                AND v.seq = OLD.seq
                AND v.revision = r.revision
          );
END;

PRAGMA user_version = 4;
