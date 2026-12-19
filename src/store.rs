use crate::error::Result;
use crate::journal::{Decision, Entry, Journal, known_writer};
use crate::paths::create_private_dir;
use crate::text::normalize;
use crate::time::now_millis;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::Value;
use std::path::Path;

pub(crate) const RETRY_PERIOD_DAYS: i64 = 30;
pub(crate) const PROPOSAL_PREFIX: &str = "proposal-";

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
    journal: Journal,
    /// None when the decisions are another secretary's, which nothing here
    /// may add to.
    writer: Option<String>,
}

fn ordered<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a <= b { (a, b) } else { (b, a) }
}

impl Store {
    /// Opens what this computer keeps in `states` and the decisions it shares
    /// with others through `shared`.
    pub fn open(states: &Path, shared: &Path, new_writer: &str) -> Result<Self> {
        create_private_dir(states)?;
        let journal = Journal::open(shared.join("decisions"))?;
        let store = match known_writer(states, &journal)? {
            Some(writer) => Self::connect(states, journal, &writer)?,
            None => Self::begin(states, shared, journal, new_writer)?,
        };
        store.take_in()?;
        Ok(store)
    }

    /// Reads the decisions in the archive of another secretary as they are
    /// now, and whether all of them could be read. What is concluded from its
    /// files is known to this process alone.
    pub fn follow(shared: &Path) -> Result<(Self, bool)> {
        let store = Self::with(
            Connection::open_in_memory()?,
            Journal::at(shared.join("decisions")),
            None,
        )?;
        let whole = store.take_in()?;
        Ok((store, whole))
    }

    fn connect(states: &Path, journal: Journal, writer: &str) -> Result<Self> {
        let db = Connection::open(states.join(format!("{writer}.sqlite3")))?;
        Self::with(db, journal, Some(writer.to_string()))
    }

    fn with(db: Connection, journal: Journal, writer: Option<String>) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS receipts (
                 key TEXT PRIMARY KEY, input TEXT NOT NULL, response TEXT NOT NULL,
                 created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS started_saves (
                 key TEXT PRIMARY KEY, input TEXT NOT NULL, id TEXT NOT NULL,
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
                 created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS locations (id TEXT PRIMARY KEY, path TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS formers (
                 path TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY (path, id));
             CREATE TABLE IF NOT EXISTS path_ids (path TEXT PRIMARY KEY, id TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS retired (id TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS discarded (
                 id TEXT PRIMARY KEY, at INTEGER NOT NULL, merged_into TEXT);
             CREATE TABLE IF NOT EXISTS decisions (
                 at INTEGER NOT NULL, writer TEXT NOT NULL, line TEXT NOT NULL UNIQUE);
             CREATE TABLE IF NOT EXISTS taken_in (name TEXT PRIMARY KEY, stamp TEXT NOT NULL);",
        )?;
        Ok(Self {
            db,
            journal,
            writer,
        })
    }

    fn begin(states: &Path, shared: &Path, journal: Journal, writer: &str) -> Result<Self> {
        // Earlier builds kept one database inside the archive directory,
        // where synchronizing it could damage it.
        let earlier = shared.join("archive.sqlite3");
        let carried = earlier.exists();
        if carried {
            let state = states.join(format!("{writer}.sqlite3"));
            Connection::open(&earlier)?.execute("VACUUM INTO ?1", [state.to_string_lossy()])?;
        }
        let store = Self::connect(states, journal, writer)?;
        let mut entries = Vec::new();
        if carried {
            let first = now_millis();
            for (at, decision) in (first..).zip(store.decisions_in_tables()?) {
                entries.push(Entry {
                    at,
                    by: writer.to_string(),
                    decision,
                });
            }
        }
        // Written last: without its journal, a state left by an interrupted
        // run is ignored and the next run starts over.
        store.journal.create(writer, &entries)?;
        if carried {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(shared.join(format!("archive.sqlite3{suffix}")));
            }
        }
        Ok(store)
    }

    fn decisions_in_tables(&self) -> Result<Vec<Decision>> {
        let mut found = Vec::new();
        let mut facets = self
            .db
            .prepare("SELECT doc, facet, value, mark FROM facets ORDER BY rowid")?;
        for row in facets.query_map([], |row| {
            Ok(Decision::Mark {
                doc: row.get(0)?,
                facet: row.get(1)?,
                value: row.get(2)?,
                mark: row.get(3)?,
            })
        })? {
            found.push(row?);
        }
        let mut pairs = self
            .db
            .prepare("SELECT a, b, state FROM pairs ORDER BY rowid")?;
        for row in pairs.query_map([], |row| {
            Ok(Decision::Pair {
                a: row.get(0)?,
                b: row.get(1)?,
                state: row.get(2)?,
            })
        })? {
            found.push(row?);
        }
        for (topic, alias) in self.aliases()? {
            found.push(Decision::Alias { topic, alias });
        }
        for (path, id) in self.path_ids()? {
            found.push(Decision::Identify { path, id });
        }
        let mut retired = self.db.prepare("SELECT id FROM retired ORDER BY rowid")?;
        for row in retired.query_map([], |row| {
            Ok(Decision::Retire {
                id: row.get(0)?,
                path: None,
            })
        })? {
            found.push(row?);
        }
        Ok(found)
    }

    /// Takes in the decisions made elsewhere since the last time, and tells
    /// whether every journal could be read. Nothing is forgotten when a
    /// journal is missing: a folder that is still synchronizing may not have
    /// it yet.
    pub fn take_in(&self) -> Result<bool> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let mut news = false;
        let mut whole = true;
        for file in self.journal.files()? {
            let known: Option<String> = tx
                .query_row(
                    "SELECT stamp FROM taken_in WHERE name = ?1",
                    [&file.name],
                    |row| row.get(0),
                )
                .optional()?;
            if known.as_deref() == Some(file.stamp.as_str()) {
                continue;
            }
            let Ok((lines, complete)) = file.lines() else {
                whole = false;
                continue;
            };
            for line in lines {
                if let Ok(entry) = serde_json::from_str::<Entry>(&line) {
                    news |= tx.execute(
                        "INSERT OR IGNORE INTO decisions (at, writer, line) VALUES (?1, ?2, ?3)",
                        params![entry.at, entry.by, line],
                    )? > 0;
                }
            }
            whole &= complete;
            if complete {
                tx.execute(
                    "INSERT OR REPLACE INTO taken_in (name, stamp) VALUES (?1, ?2)",
                    [&file.name, &file.stamp],
                )?;
            }
        }
        if news {
            tx.execute_batch(
                "DELETE FROM facets; DELETE FROM pairs; DELETE FROM aliases;
                 DELETE FROM path_ids; DELETE FROM retired; DELETE FROM discarded;",
            )?;
            let mut statement = tx.prepare("SELECT line FROM decisions ORDER BY at, writer")?;
            let lines = statement.query_map([], |row| row.get::<_, String>(0))?;
            for line in lines {
                if let Ok(entry) = serde_json::from_str::<Entry>(&line?) {
                    self.apply(&entry)?;
                }
            }
        }
        tx.commit()?;
        Ok(whole)
    }

    fn record(&self, decision: Decision) -> Result<()> {
        let Some(writer) = &self.writer else {
            return self.apply(&Entry {
                at: now_millis(),
                by: String::new(),
                decision,
            });
        };
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        // Later than everything known here, so that a decision made after
        // seeing another one wins even when the clocks disagree.
        let latest: Option<i64> =
            tx.query_row("SELECT max(at) FROM decisions", [], |row| row.get(0))?;
        let entry = Entry {
            at: latest.map_or(0, |at| at + 1).max(now_millis()),
            by: writer.clone(),
            decision,
        };
        // Recorded even when it changes nothing here: withdrawing a choice
        // must also outweigh the same choice still arriving from elsewhere.
        self.apply(&entry)?;
        tx.execute(
            "INSERT INTO decisions (at, writer, line) VALUES (?1, ?2, ?3)",
            params![entry.at, entry.by, entry.line()],
        )?;
        self.journal.append(&entry)?;
        tx.commit()?;
        Ok(())
    }

    fn apply(&self, entry: &Entry) -> Result<()> {
        match &entry.decision {
            Decision::Mark {
                doc,
                facet,
                value,
                mark,
            } => {
                if matches!(facet.as_str(), "date" | "kind") && mark == Mark::Explicit.as_str() {
                    self.db.execute(
                        "DELETE FROM facets WHERE doc = ?1 AND facet = ?2 AND mark = 'explicit'",
                        params![doc, facet],
                    )?;
                }
                self.db.execute(
                    "INSERT OR IGNORE INTO facets (doc, facet, value, mark) VALUES (?1, ?2, ?3, ?4)",
                    params![doc, facet, value, mark],
                )?;
            }
            Decision::Unmark {
                doc,
                facet,
                value,
                mark,
            } => {
                let key = value.as_deref().map(normalize);
                for row in self.facets(doc)? {
                    if row.facet == *facet
                        && row.mark.as_str() == mark
                        && key.as_ref().is_none_or(|key| normalize(&row.value) == *key)
                    {
                        self.db.execute(
                            "DELETE FROM facets
                             WHERE doc = ?1 AND facet = ?2 AND value = ?3 AND mark = ?4",
                            params![doc, facet, row.value, mark],
                        )?;
                    }
                }
            }
            Decision::Pair { a, b, state } => {
                let (a, b) = ordered(a, b);
                match state {
                    Some(state) => self.db.execute(
                        "INSERT OR REPLACE INTO pairs (a, b, state) VALUES (?1, ?2, ?3)",
                        params![a, b, state],
                    )?,
                    None => self
                        .db
                        .execute("DELETE FROM pairs WHERE a = ?1 AND b = ?2", [a, b])?,
                };
            }
            Decision::Alias { topic, alias } => {
                self.db.execute(
                    "INSERT OR IGNORE INTO aliases (topic, alias) VALUES (?1, ?2)",
                    [topic, alias],
                )?;
            }
            Decision::Unalias { topic, alias } => {
                self.db.execute(
                    "DELETE FROM aliases WHERE topic = ?1 AND alias = ?2",
                    [topic, alias],
                )?;
            }
            Decision::Identify { path, id } => {
                self.db
                    .execute("DELETE FROM path_ids WHERE id = ?1", [id])?;
                self.db.execute("DELETE FROM retired WHERE id = ?1", [id])?;
                self.db.execute(
                    "INSERT OR REPLACE INTO path_ids (path, id) VALUES (?1, ?2)",
                    [path, id],
                )?;
            }
            Decision::Assume { path, id } => {
                if self.path_id(path)?.is_none()
                    && self.path_of_id(id)?.is_none()
                    && self.discarded(id)?.is_none()
                {
                    self.db.execute("DELETE FROM retired WHERE id = ?1", [id])?;
                    self.db.execute(
                        "INSERT INTO path_ids (path, id) VALUES (?1, ?2)",
                        [path, id],
                    )?;
                }
            }
            Decision::Retire { id, path } => {
                let placed = self.path_of_id(id)?;
                if path.is_some() && placed.is_some() && placed != *path {
                    return Ok(());
                }
                self.db
                    .execute("DELETE FROM path_ids WHERE id = ?1", [id])?;
                self.db
                    .execute("INSERT OR IGNORE INTO retired (id) VALUES (?1)", [id])?;
            }
            Decision::Discard { id, into } => {
                self.db
                    .execute("DELETE FROM path_ids WHERE id = ?1", [id])?;
                self.db
                    .execute("INSERT OR IGNORE INTO retired (id) VALUES (?1)", [id])?;
                self.db.execute(
                    "INSERT OR REPLACE INTO discarded (id, at, merged_into) VALUES (?1, ?2, ?3)",
                    params![id, entry.at, into],
                )?;
            }
            Decision::Restore { id } => {
                self.db.execute("DELETE FROM retired WHERE id = ?1", [id])?;
                self.db
                    .execute("DELETE FROM discarded WHERE id = ?1", [id])?;
            }
        }
        Ok(())
    }

    pub fn purge_receipts(&self, now: i64) -> Result<()> {
        let oldest = now - RETRY_PERIOD_DAYS * 86_400;
        self.db
            .execute("DELETE FROM receipts WHERE created < ?1", [oldest])?;
        self.db
            .execute("DELETE FROM started_saves WHERE created < ?1", [oldest])?;
        Ok(())
    }

    pub fn started_save(&self, key: &str) -> Result<Option<(String, String)>> {
        Ok(self
            .db
            .query_row(
                "SELECT input, id FROM started_saves WHERE key = ?1",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn start_save(&self, key: &str, input: &str, id: &str, now: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO started_saves (key, input, id, created) VALUES (?1, ?2, ?3, ?4)",
            params![key, input, id, now],
        )?;
        Ok(())
    }

    pub fn finish_save(&self, key: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM started_saves WHERE key = ?1", [key])?;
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
        self.record(Decision::Mark {
            doc: doc.into(),
            facet: facet.into(),
            value: value.into(),
            mark: mark.as_str().into(),
        })
    }

    pub fn unmark(&self, doc: &str, facet: &str, value: Option<&str>, mark: Mark) -> Result<()> {
        self.record(Decision::Unmark {
            doc: doc.into(),
            facet: facet.into(),
            value: value.map(str::to_string),
            mark: mark.as_str().into(),
        })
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
        self.record(Decision::Pair {
            a: a.into(),
            b: b.into(),
            state: state.map(|s| s.as_str().into()),
        })
    }

    pub fn aliases(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT topic, alias FROM aliases ORDER BY topic, alias")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn add_alias(&self, topic: &str, alias: &str) -> Result<()> {
        self.record(Decision::Alias {
            topic: topic.into(),
            alias: alias.into(),
        })
    }

    pub fn remove_alias(&self, topic: &str, alias: &str) -> Result<()> {
        self.record(Decision::Unalias {
            topic: topic.into(),
            alias: alias.into(),
        })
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
        Ok(format!("{PROPOSAL_PREFIX}{}", self.db.last_insert_rowid()))
    }

    pub fn proposal(&self, id: &str) -> Result<Option<(String, String)>> {
        let Some(number) = id
            .strip_prefix(PROPOSAL_PREFIX)
            .and_then(|n| n.parse::<i64>().ok())
        else {
            return Ok(None);
        };
        Ok(self
            .db
            .query_row(
                "SELECT doc, text FROM proposals WHERE id = ?1",
                [number],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn location(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT path FROM locations WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Remembers that the document was here, unless it is now at `path`.
    fn leave_location(&self, id: &str, path: Option<&str>) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO formers (path, id)
             SELECT path, id FROM locations WHERE id = ?1 AND path IS NOT ?2",
            params![id, path],
        )?;
        Ok(())
    }

    /// The paths documents had before, with their references.
    pub fn formers(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self.db.prepare("SELECT path, id FROM formers")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn set_location(&self, id: &str, path: &str) -> Result<()> {
        self.leave_location(id, Some(path))?;
        self.db.execute(
            "INSERT OR REPLACE INTO locations (id, path) VALUES (?1, ?2)",
            [id, path],
        )?;
        Ok(())
    }

    pub fn path_id(&self, path: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT id FROM path_ids WHERE path = ?1", [path], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn path_of_id(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT path FROM path_ids WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_path_id(&self, path: &str, id: &str) -> Result<()> {
        self.record(Decision::Identify {
            path: path.into(),
            id: id.into(),
        })
    }

    pub fn assume_path_id(&self, path: &str, id: &str) -> Result<()> {
        self.record(Decision::Assume {
            path: path.into(),
            id: id.into(),
        })
    }

    pub fn forget_location(&self, id: &str) -> Result<()> {
        self.leave_location(id, None)?;
        self.db
            .execute("DELETE FROM locations WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn forget_identity(&self, id: &str, path: &str) -> Result<()> {
        self.forget_location(id)?;
        self.record(Decision::Retire {
            id: id.into(),
            path: Some(path.into()),
        })
    }

    pub fn discard(&self, id: &str, into: Option<&str>) -> Result<()> {
        self.forget_location(id)?;
        self.record(Decision::Discard {
            id: id.into(),
            into: into.map(str::to_string),
        })
    }

    pub fn restore(&self, id: &str) -> Result<()> {
        self.record(Decision::Restore { id: id.into() })
    }

    /// When the document was moved to the trash, in milliseconds, and the
    /// document it was merged into.
    pub fn discarded(&self, id: &str) -> Result<Option<(i64, Option<String>)>> {
        Ok(self
            .db
            .query_row(
                "SELECT at, merged_into FROM discarded WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn forget_texts(&self, doc: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM replaced WHERE doc = ?1", [doc])?;
        self.db
            .execute("DELETE FROM proposals WHERE doc = ?1", [doc])?;
        Ok(())
    }

    pub fn path_ids(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self.db.prepare("SELECT path, id FROM path_ids")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn is_retired(&self, id: &str) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT 1 FROM retired WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }
}
