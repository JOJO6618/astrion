"""检查点版本触发器回归：UPSERT 下不能抛 UNIQUE 冲突。

背景：`write_message` 用 `INSERT ... ON CONFLICT DO UPDATE` 写 `messages`，
而检查点触发器原本靠 `INSERT OR IGNORE` 去重。SQLite 在外层 UPSERT 语句下
不会把触发器内的冲突降级为忽略，于是同一 revision 内第二次改写同一条消息
会抛 `UNIQUE constraint failed: checkpoint_message_versions...`，整个保存事务
失败、任务被判定 failed，已生成的回复一并丢失。

测试直接读取生产 SQL 文件，避免测试副本与实现漂移。
"""
import sqlite3
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SQL_DIR = ROOT / "backend-rust" / "src" / "conversation_db"

# 与 backend-rust/src/conversation_db.rs::write_message 保持一致。
UPSERT = (
    "INSERT INTO messages VALUES(?,?,?,?,?) "
    "ON CONFLICT(conversation,seq) DO UPDATE SET "
    "body=excluded.body,message_id=excluded.message_id,role=excluded.role "
    "WHERE messages.body<>excluded.body"
)

# 升级前的 v3 定义：靠 OR IGNORE 去重。仅用于构造旧库，生产 SQL 已不再使用。
LEGACY_SQL = """
CREATE TABLE checkpoint_revisions (
    conversation TEXT PRIMARY KEY NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0)
) WITHOUT ROWID;
CREATE TABLE checkpoint_message_versions (
    conversation TEXT NOT NULL,
    seq INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (conversation, seq, revision)
) WITHOUT ROWID;
CREATE TRIGGER checkpoint_message_updated BEFORE UPDATE OF body ON messages
WHEN OLD.body <> NEW.body
BEGIN
    INSERT OR IGNORE INTO checkpoint_message_versions
        SELECT OLD.conversation, OLD.seq, revision, OLD.body
        FROM checkpoint_revisions WHERE conversation = OLD.conversation;
END;
CREATE TRIGGER checkpoint_message_deleted BEFORE DELETE ON messages
BEGIN
    INSERT OR IGNORE INTO checkpoint_message_versions
        SELECT OLD.conversation, OLD.seq, revision, OLD.body
        FROM checkpoint_revisions WHERE conversation = OLD.conversation;
END;
PRAGMA user_version = 3;
"""


def read_sql(name):
    return (SQL_DIR / name).read_text(encoding="utf-8")


class CheckpointTriggerTest(unittest.TestCase):
    def setUp(self):
        self.conn = sqlite3.connect(":memory:")
        self.conn.executescript(read_sql("schema.sql"))
        self.conn.executescript(read_sql("checkpoint_versions.sql"))
        self.conn.execute("INSERT INTO conversations VALUES('c1','{}',1,0)")
        self.conn.commit()

    def tearDown(self):
        self.conn.close()

    def capture(self, revision=1):
        self.conn.execute(
            "INSERT INTO checkpoint_revisions VALUES('c1',?) "
            "ON CONFLICT(conversation) DO UPDATE SET revision=excluded.revision",
            (revision,),
        )
        self.conn.commit()

    def write(self, seq, body):
        self.conn.execute(UPSERT, ("c1", seq, f"m{seq}", "tool", body))
        self.conn.commit()

    def preimages(self, seq):
        return self.conn.execute(
            "SELECT body FROM checkpoint_message_versions "
            "WHERE conversation='c1' AND seq=? ORDER BY revision",
            (seq,),
        ).fetchall()

    def test_upsert_twice_in_same_revision(self):
        """核心回归：同一 revision 内两次 UPSERT 同一条消息不得抛冲突。"""
        self.capture(1)
        self.write(0, '{"content":"first"}')
        self.write(0, '{"content":"second"}')
        self.write(0, '{"content":"third"}')

    def test_preimage_keeps_first_body(self):
        """preimage 语义不变：保留该 revision 内第一次改写前的正文。"""
        self.capture(7)
        self.write(0, '{"content":"v1"}')
        self.write(0, '{"content":"v2"}')
        self.write(0, '{"content":"v3"}')
        rows = self.preimages(0)
        self.assertEqual(len(rows), 1, "同一 revision 只保留一份 preimage")
        self.assertIn('"v1"', rows[0][0])

    def test_plain_update_twice_still_ignores_duplicate(self):
        """普通 UPDATE 路径不回退。"""
        self.capture(1)
        self.write(0, '{"content":"v1"}')
        for body in ('{"content":"v2"}', '{"content":"v3"}'):
            self.conn.execute(
                "UPDATE messages SET body=? WHERE conversation='c1' AND seq=0", (body,)
            )
            self.conn.commit()
        self.assertEqual(len(self.preimages(0)), 1)

    def test_delete_then_reinsert_in_same_revision(self):
        """删除后重插同一 seq 不得抛冲突，且只留一份 preimage。"""
        self.capture(1)
        self.write(0, '{"content":"v1"}')
        self.conn.execute("DELETE FROM messages WHERE conversation='c1' AND seq=0")
        self.conn.commit()
        self.write(0, '{"content":"v1"}')
        self.write(0, '{"content":"v2"}')
        self.assertEqual(len(self.preimages(0)), 1)

    def test_new_revision_keeps_separate_preimage(self):
        """新 revision 应记录新的 preimage，不覆盖旧 revision 的。"""
        self.capture(1)
        self.write(0, '{"content":"v1"}')
        self.write(0, '{"content":"v2"}')
        self.capture(2)
        self.write(0, '{"content":"v3"}')
        revisions = self.conn.execute(
            "SELECT DISTINCT revision FROM checkpoint_message_versions "
            "WHERE conversation='c1' AND seq=0 ORDER BY revision"
        ).fetchall()
        self.assertEqual([r[0] for r in revisions], [1, 2])

    def test_schema_version_is_4(self):
        version = self.conn.execute("PRAGMA user_version").fetchone()[0]
        self.assertEqual(version, 4)

    def test_sql_file_is_rerunnable(self):
        """升级路径依赖重跑该文件，必须幂等。"""
        for _ in range(3):
            self.conn.executescript(read_sql("checkpoint_versions.sql"))
        self.assertEqual(
            self.conn.execute("PRAGMA user_version").fetchone()[0], 4
        )


class LegacyUpgradeTest(unittest.TestCase):
    """v3 旧库升级后必须换成新触发器，否则老库会继续崩。"""

    def setUp(self):
        self.conn = sqlite3.connect(":memory:")
        self.conn.executescript(read_sql("schema.sql"))
        self.conn.executescript(LEGACY_SQL)
        self.conn.execute("INSERT INTO conversations VALUES('c1','{}',1,0)")
        self.conn.commit()

    def tearDown(self):
        self.conn.close()

    def upgrade(self):
        self.conn.executescript(read_sql("checkpoint_versions.sql"))

    def write(self, seq, body):
        self.conn.execute(UPSERT, ("c1", seq, f"m{seq}", "tool", body))
        self.conn.commit()

    def test_legacy_definition_reproduces_original_failure(self):
        """确认旧定义确实会炸，证明这个测试盯的是真问题。"""
        self.conn.execute("INSERT INTO checkpoint_revisions VALUES('c1',1)")
        self.conn.commit()
        # 首次 UPSERT 是插入，第二次才建立 preimage，第三次才撞上重复插入。
        self.write(0, '{"content":"v1"}')
        self.write(0, '{"content":"v2"}')
        with self.assertRaises(sqlite3.IntegrityError) as caught:
            self.write(0, '{"content":"v3"}')
        self.assertIn("checkpoint_message_versions", str(caught.exception))

    def test_upgrade_replaces_trigger_and_bumps_version(self):
        self.upgrade()
        self.assertEqual(self.conn.execute("PRAGMA user_version").fetchone()[0], 4)
        sql = self.conn.execute(
            "SELECT sql FROM sqlite_master WHERE name='checkpoint_message_updated'"
        ).fetchone()[0]
        self.assertNotIn("OR IGNORE", sql)

        self.conn.execute("INSERT INTO checkpoint_revisions VALUES('c1',1)")
        self.conn.commit()
        self.write(0, '{"content":"v1"}')
        self.write(0, '{"content":"v2"}')
        self.write(0, '{"content":"v3"}')

    def test_upgrade_keeps_existing_preimages(self):
        self.conn.execute("INSERT INTO checkpoint_revisions VALUES('c1',1)")
        self.conn.execute(
            "INSERT INTO checkpoint_message_versions VALUES('c1',0,1,'{\"content\":\"old\"}')"
        )
        self.conn.commit()
        self.upgrade()
        rows = self.conn.execute(
            "SELECT body FROM checkpoint_message_versions WHERE conversation='c1'"
        ).fetchall()
        self.assertEqual(len(rows), 1)
        self.assertIn("old", rows[0][0])


if __name__ == "__main__":
    unittest.main()
