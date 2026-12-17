use crate::error::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::path::Path;

pub(crate) const RETRY_PERIOD_DAYS: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Caller,
    Explicit,
    Rejected,
}

impl Mark {
    fn as_str(self) -> &'static str {
        match self {
            Self::Caller => "caller",
            Self::Explicit => "explicit",
            Self::Rejected => "rejected",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "caller" => Some(Self::Caller),
            "explicit" => Some(Self::Explicit),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

pub(crate) struct FacetRow {
    pub facet: String,
    pub value: String,
    pub mark: Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PairState {
    Suggested,
    Confirmed,
    Rejected,
}

impl PairState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Suggested => "suggested",
            Self::Confirmed => "confirmed",
            Self::Rejected => "rejected",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "confirmed" => Self::Confirmed,
            "rejected" => Self::Rejected,
            _ => Self::Suggested,
        }
    }
}

pub(crate) enum Receipt {
    New,
    Repeat(Value),
    Reused,
}

pub(crate) struct Store {
    db: Connection,
}

fn ordered<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a <= b { (a, b) } else { (b, a) }
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let db = Connection::open(dir.join("archive.sqlite3"))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS receipts (
                 key TEXT PRIMARY KEY, input TEXT NOT NULL, response TEXT NOT NULL,
                 created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS facets (
                 doc TEXT NOT NULL, facet TEXT NOT NULL, value TEXT NOT NULL, mark TEXT NOT NULL,
                 PRIMARY KEY (doc, facet, value, mark));
             CREATE TABLE IF NOT EXISTS pairs (
                 a TEXT NOT NULL, b TEXT NOT NULL, state TEXT NOT NULL, PRIMARY KEY (a, b));
             CREATE TABLE IF NOT EXISTS aliases (
                 topic TEXT NOT NULL, alias TEXT NOT NULL, PRIMARY KEY (topic, alias));
             CREATE TABLE IF NOT EXISTS suggestions (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL,
                 state TEXT NOT NULL DEFAULT 'pending');
             CREATE TABLE IF NOT EXISTS replaced (doc TEXT PRIMARY KEY, text BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS proposals (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, doc TEXT NOT NULL, text TEXT NOT NULL,
                 created INTEGER NOT NULL);",
        )?;
        Ok(Self { db })
    }

    pub fn purge_receipts(&self, now: i64) -> Result<()> {
        self.db.execute(
            "DELETE FROM receipts WHERE created < ?1",
            [now - RETRY_PERIOD_DAYS * 86_400],
        )?;
        Ok(())
    }

    pub fn receipt(&self, key: &str, input: &str) -> Result<Receipt> {
        let found: Option<(String, String)> = self
            .db
            .query_row(
                "SELECT input, response FROM receipts WHERE key = ?1",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(match found {
            None => Receipt::New,
            Some((stored, response)) if stored == input => {
                Receipt::Repeat(serde_json::from_str(&response).unwrap_or(Value::Null))
            }
            Some(_) => Receipt::Reused,
        })
    }

    pub fn keep_receipt(&self, key: &str, input: &str, response: &Value, now: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO receipts (key, input, response, created) VALUES (?1, ?2, ?3, ?4)",
            params![key, input, response.to_string(), now],
        )?;
        Ok(())
    }

    pub fn facets(&self, doc: &str) -> Result<Vec<FacetRow>> {
        let mut statement = self.db.prepare_cached(
            "SELECT facet, value, mark FROM facets WHERE doc = ?1 ORDER BY rowid",
        )?;
        let rows = statement.query_map([doc], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (facet, value, mark) = row?;
            if let Some(mark) = Mark::parse(&mark) {
                found.push(FacetRow { facet, value, mark });
            }
        }
        Ok(found)
    }

    pub fn all_facet_values(&self, facet: &str) -> Result<Vec<String>> {
        let mut statement = self.db.prepare_cached(
            "SELECT DISTINCT value FROM facets WHERE facet = ?1 AND mark != 'rejected'",
        )?;
        let rows = statement.query_map([facet], |row| row.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn mark(&self, doc: &str, facet: &str, value: &str, mark: Mark) -> Result<()> {
        if matches!(facet, "date" | "kind") && mark == Mark::Explicit {
            self.db.execute(
                "DELETE FROM facets WHERE doc = ?1 AND facet = ?2 AND mark = 'explicit'",
                params![doc, facet],
            )?;
        }
        self.db.execute(
            "INSERT OR IGNORE INTO facets (doc, facet, value, mark) VALUES (?1, ?2, ?3, ?4)",
            params![doc, facet, value, mark.as_str()],
        )?;
        Ok(())
    }

    pub fn unmark(&self, doc: &str, facet: &str, value: Option<&str>, mark: Mark) -> Result<()> {
        match value {
            Some(value) => self.db.execute(
                "DELETE FROM facets WHERE doc = ?1 AND facet = ?2 AND value = ?3 AND mark = ?4",
                params![doc, facet, value, mark.as_str()],
            )?,
            None => self.db.execute(
                "DELETE FROM facets WHERE doc = ?1 AND facet = ?2 AND mark = ?3",
                params![doc, facet, mark.as_str()],
            )?,
        };
        Ok(())
    }

    pub fn pair(&self, a: &str, b: &str) -> Result<Option<PairState>> {
        let (a, b) = ordered(a, b);
        let state: Option<String> = self
            .db
            .query_row(
                "SELECT state FROM pairs WHERE a = ?1 AND b = ?2",
                [a, b],
                |row| row.get(0),
            )
            .optional()?;
        Ok(state.as_deref().map(PairState::parse))
    }

    pub fn pairs_of(&self, doc: &str) -> Result<Vec<(String, PairState)>> {
        let mut statement = self.db.prepare_cached(
            "SELECT CASE WHEN a = ?1 THEN b ELSE a END, state FROM pairs
             WHERE a = ?1 OR b = ?1 ORDER BY rowid",
        )?;
        let rows = statement.query_map([doc], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (other, state) = row?;
            found.push((other, PairState::parse(&state)));
        }
        Ok(found)
    }

    pub fn set_pair(&self, a: &str, b: &str, state: Option<PairState>) -> Result<()> {
        let (a, b) = ordered(a, b);
        match state {
            Some(state) => self.db.execute(
                "INSERT OR REPLACE INTO pairs (a, b, state) VALUES (?1, ?2, ?3)",
                params![a, b, state.as_str()],
            )?,
            None => self
                .db
                .execute("DELETE FROM pairs WHERE a = ?1 AND b = ?2", [a, b])?,
        };
        Ok(())
    }

    pub fn aliases(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT topic, alias FROM aliases ORDER BY topic, alias")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn add_alias(&self, topic: &str, alias: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO aliases (topic, alias) VALUES (?1, ?2)",
            [topic, alias],
        )?;
        Ok(())
    }

    pub fn remove_alias(&self, topic: &str, alias: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM aliases WHERE topic = ?1 AND alias = ?2",
            [topic, alias],
        )?;
        Ok(())
    }

    pub fn add_suggestion(&self, body: &Value) -> Result<String> {
        self.db.execute(
            "INSERT INTO suggestions (body) VALUES (?1)",
            [body.to_string()],
        )?;
        Ok(format!("s{}", self.db.last_insert_rowid()))
    }

    pub fn suggestion(&self, id: &str) -> Result<Option<Value>> {
        let Some(number) = id.strip_prefix('s').and_then(|n| n.parse::<i64>().ok()) else {
            return Ok(None);
        };
        let body: Option<String> = self
            .db
            .query_row(
                "SELECT body FROM suggestions WHERE id = ?1",
                [number],
                |row| row.get(0),
            )
            .optional()?;
        Ok(body.and_then(|b| serde_json::from_str(&b).ok()))
    }

    pub fn settle_suggestion(&self, id: &str, state: &str) -> Result<()> {
        if let Some(number) = id.strip_prefix('s').and_then(|n| n.parse::<i64>().ok()) {
            self.db.execute(
                "UPDATE suggestions SET state = ?1 WHERE id = ?2",
                params![state, number],
            )?;
        }
        Ok(())
    }

    pub fn replaced(&self, doc: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .db
            .query_row("SELECT text FROM replaced WHERE doc = ?1", [doc], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn keep_replaced(&self, doc: &str, bytes: &[u8]) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO replaced (doc, text) VALUES (?1, ?2)",
            params![doc, bytes],
        )?;
        Ok(())
    }

    pub fn keep_proposal(&self, doc: &str, text: &str, now: i64) -> Result<String> {
        self.db.execute(
            "INSERT INTO proposals (doc, text, created) VALUES (?1, ?2, ?3)",
            params![doc, text, now],
        )?;
        Ok(format!("p{}", self.db.last_insert_rowid()))
    }
}
