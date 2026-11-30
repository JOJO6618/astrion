ALTER TABLE child_task ADD COLUMN history_generation INTEGER NOT NULL DEFAULT 0;

CREATE TRIGGER child_history_generation AFTER UPDATE ON child_task
WHEN NEW.record IS NOT OLD.record OR NEW.context IS NOT OLD.context
    OR NEW.stats IS NOT OLD.stats OR NEW.output IS NOT OLD.output
    OR NEW.activity_tail IS NOT OLD.activity_tail
BEGIN
    UPDATE child_task SET history_generation=history_generation+1 WHERE id=NEW.id;
END;

CREATE TABLE child_checkpoint (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL REFERENCES child_task(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    message TEXT NOT NULL,
    created_at REAL NOT NULL,
    execution_root TEXT NOT NULL,
    message_count INTEGER NOT NULL,
    context TEXT NOT NULL,
    output TEXT,
    final_result TEXT,
    activity_offset INTEGER NOT NULL,
    UNIQUE(task_id, work_id)
) STRICT;
CREATE INDEX child_checkpoint_task ON child_checkpoint(task_id, seq);

-- Checkpoints share the live message rows until compression or restoration
-- rewrites them. A preimage serves every snapshot since the previous preimage.
CREATE TABLE child_checkpoint_message (
    task_id TEXT NOT NULL REFERENCES child_task(id) ON DELETE CASCADE,
    message_seq INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY(task_id, message_seq, revision)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER child_checkpoint_preimage BEFORE DELETE ON child_message
WHEN EXISTS(SELECT 1 FROM child_checkpoint WHERE task_id=OLD.task_id AND message_count>OLD.seq)
BEGIN
    INSERT OR IGNORE INTO child_checkpoint_message
    -- The high-water mark also includes checkpoints removed by a restore.
    -- Reusing a surviving checkpoint's lower sequence could hide its preimage.
    SELECT OLD.task_id, OLD.seq, seq, OLD.body
    FROM sqlite_sequence WHERE name='child_checkpoint';
END;

CREATE TABLE child_restore_commit (
    task_id TEXT NOT NULL REFERENCES child_task(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL,
    transaction_id TEXT NOT NULL,
    checkpoint_seq INTEGER NOT NULL,
    PRIMARY KEY(task_id, transaction_id)
) STRICT, WITHOUT ROWID;

PRAGMA user_version = 3;
