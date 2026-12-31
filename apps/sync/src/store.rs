//! What is kept: spaces, and the sealed boxes in them. Nothing in here can open one.
use rusqlite::{Connection, OptionalExtension, params};
use std::{path::Path, sync::Mutex};

pub struct Limits {
    /// Bytes of one box, of one space, and how many boxes a space has.
    pub one: usize,
    pub space: i64,
    pub boxes: i64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            one: 32 << 20,
            space: 2 << 30,
            boxes: 50_000,
        }
    }
}
pub struct Row {
    pub id: String,
    pub rev: i64,
    pub seq: i64,
    pub size: i64,
}
pub struct Space {
    pub token: Vec<u8>,
    /// Another one means: this is not the store you have known, start over.
    pub epoch: String,
    pub seq: i64,
    pub bytes: i64,
    pub boxes: i64,
}
pub enum Put {
    Done {
        rev: i64,
        seq: i64,
    },
    /// Somebody was faster. `rev` is what is there now, 0 for nothing.
    Behind {
        rev: i64,
    },
    Full,
    NoSpace,
}
pub struct Store {
    db: Mutex<Connection>,
    pub limits: Limits,
}
type R<T> = rusqlite::Result<T>;
impl Store {
    pub fn open(path: &Path, limits: Limits) -> R<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA auto_vacuum = INCREMENTAL;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS spaces (
                 id TEXT PRIMARY KEY, token BLOB NOT NULL, epoch TEXT NOT NULL,
                 seq INTEGER NOT NULL DEFAULT 0, bytes INTEGER NOT NULL DEFAULT 0,
                 boxes INTEGER NOT NULL DEFAULT 0, made INTEGER NOT NULL DEFAULT (unixepoch())
             ) STRICT;
             CREATE TABLE IF NOT EXISTS boxes (
                 space TEXT NOT NULL REFERENCES spaces(id) ON DELETE CASCADE, id TEXT NOT NULL,
                 rev INTEGER NOT NULL, seq INTEGER NOT NULL, data BLOB NOT NULL,
                 PRIMARY KEY (space, id)
             ) STRICT;
             CREATE INDEX IF NOT EXISTS boxes_seq ON boxes (space, seq);",
        )?;
        Ok(Self {
            db: Mutex::new(db),
            limits,
        })
    }
    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic inside a transaction has rolled it back.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn alive(&self) -> bool {
        self.db().query_row("SELECT 1", [], |_| Ok(())).is_ok()
    }
    /// False: there is one with this name.
    pub fn make(&self, id: &str, token: &[u8], epoch: &str) -> R<bool> {
        let n = self.db().execute(
            "INSERT INTO spaces (id, token, epoch) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![id, token, epoch],
        )?;
        Ok(n == 1)
    }
    pub fn space(&self, id: &str) -> R<Option<Space>> {
        self.db()
            .query_row(
                "SELECT token, epoch, seq, bytes, boxes FROM spaces WHERE id = ?1",
                [id],
                |r| {
                    Ok(Space {
                        token: r.get(0)?,
                        epoch: r.get(1)?,
                        seq: r.get(2)?,
                        bytes: r.get(3)?,
                        boxes: r.get(4)?,
                    })
                },
            )
            .optional()
    }
    /// After a backup was put back: everybody looks at everything again.
    pub fn renew(&self) -> R<usize> {
        self.db()
            .execute("UPDATE spaces SET epoch = lower(hex(randomblob(8)))", [])
    }
    pub fn drop_space(&self, id: &str) -> R<()> {
        let db = self.db();
        db.execute("DELETE FROM spaces WHERE id = ?1", [id])?;
        db.execute_batch("PRAGMA incremental_vacuum")
    }
    /// What has changed after `after`, the oldest first.
    pub fn changes(&self, space: &str, after: i64, most: i64) -> R<Vec<Row>> {
        let db = self.db();
        let mut q = db.prepare_cached(
            "SELECT id, rev, seq, length(data) FROM boxes WHERE space = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        q.query_map(params![space, after, most], |r| {
            Ok(Row {
                id: r.get(0)?,
                rev: r.get(1)?,
                seq: r.get(2)?,
                size: r.get(3)?,
            })
        })?
        .collect()
    }
    pub fn get(&self, space: &str, id: &str) -> R<Option<(i64, Vec<u8>)>> {
        self.db()
            .query_row(
                "SELECT rev, data FROM boxes WHERE space = ?1 AND id = ?2",
                [space, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
    }
    /// Only on top of what the caller has seen: `seen` is its revision, 0 for a new box.
    pub fn put(&self, space: &str, id: &str, seen: i64, data: &[u8]) -> R<Put> {
        let mut db = self.db();
        let t = db.transaction()?;
        let Some((seq, bytes, boxes)) = t
            .query_row(
                "SELECT seq, bytes, boxes FROM spaces WHERE id = ?1",
                [space],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(Put::NoSpace);
        };
        let old = t
            .query_row(
                "SELECT rev, length(data) FROM boxes WHERE space = ?1 AND id = ?2",
                [space, id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        let (rev, size) = old.unwrap_or((0, 0));
        if rev != seen {
            return Ok(Put::Behind { rev });
        }
        let bytes = bytes - size + data.len() as i64;
        let boxes = boxes + i64::from(old.is_none());
        // A smaller one always fits, so a full space can still be emptied.
        if data.len() as i64 > size && (bytes > self.limits.space || boxes > self.limits.boxes) {
            return Ok(Put::Full);
        }
        let (rev, seq) = (rev + 1, seq + 1);
        t.execute(
            "INSERT INTO boxes (space, id, rev, seq, data) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (space, id) DO UPDATE SET rev = ?3, seq = ?4, data = ?5",
            params![space, id, rev, seq, data],
        )?;
        t.execute(
            "UPDATE spaces SET seq = ?2, bytes = ?3, boxes = ?4 WHERE id = ?1",
            params![space, seq, bytes, boxes],
        )?;
        t.commit()?;
        Ok(Put::Done { rev, seq })
    }
    /// A box that nobody needs any more. It is no news for the others.
    pub fn remove(&self, space: &str, id: &str) -> R<()> {
        let mut db = self.db();
        let t = db.transaction()?;
        let size: Option<i64> = t
            .query_row(
                "SELECT length(data) FROM boxes WHERE space = ?1 AND id = ?2",
                [space, id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(size) = size {
            t.execute(
                "DELETE FROM boxes WHERE space = ?1 AND id = ?2",
                [space, id],
            )?;
            t.execute(
                "UPDATE spaces SET bytes = bytes - ?2, boxes = boxes - 1 WHERE id = ?1",
                params![space, size],
            )?;
        }
        t.commit()?;
        db.execute_batch("PRAGMA incremental_vacuum(200)")
    }
}
