use crate::archive::write_atomically;
use crate::erasure::{contains, json_holds};
use crate::error::Result;
use crate::journal::{Decision, Entry, Journal};
use crate::paths::turn;
use crate::text::{normalize, sha256_hex};
use crate::time::now_millis;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::Value;
use std::path::Path;

pub(crate) const RETRY_PERIOD_DAYS: i64 = 30;
pub(crate) const PROPOSAL_PREFIX: &str = "proposal-";

/// What Archive keeps for itself that can hold a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kept {
    /// The bytes a revision of the document replaced, named with a digest of
    /// them, since the next revision keeps others in their place.
    Replaced(String, String),
    /// A proposal by its number, and the document it is for.
    Proposal(i64, String),
    /// What is kept for retries under one key, named by a digest of the key
    /// so that the name says nothing of it.
    Retry(String),
}

fn retry_name(key: &str) -> String {
    sha256_hex(key.as_bytes())[..16].to_string()
}

fn replaced_name(bytes: &[u8]) -> String {
    sha256_hex(bytes)[..16].to_string()
}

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
    /// None when the decisions are another archive's, which nothing here
    /// may add to.
    writer: Option<String>,
}

/// The random name of an archive. What this computer keeps for one is named
/// after it, so a folder that was deleted and made anew does not inherit what
/// the previous one was told.
fn archive_id(shared: &Path, new_id: &str) -> Result<String> {
    let file = shared.join("id");
    match std::fs::read_to_string(&file) {
        Ok(id) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => return Ok(id),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    write_atomically(&file, new_id.as_bytes())?;
    Ok(new_id.to_string())
}

fn ordered<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a <= b { (a, b) } else { (b, a) }
}

impl Store {
    /// Opens what this computer keeps in `local` for the archive whose
    /// metadata is in `shared`, and takes in the decisions there. A new
    /// archive is named `new_id`, and so is a computer that is new to one.
    pub fn open(local: &Path, shared: &Path, new_id: &str) -> Result<Self> {
        let journal = Journal::open(shared.join("decisions"))?;
        let store = {
            // Commands that start together would each name the archive, and
            // SQLite fails at once when two of them set up its file.
            let _turn = turn(&local.join("open.lock"));
            let db =
                Connection::open(local.join(format!("{}.sqlite3", archive_id(shared, new_id)?)))?;
            let store = Self::with(db, journal, None)?;
            store.db.execute(
                "INSERT OR IGNORE INTO computer (one, writer) VALUES (1, ?1)",
                [new_id],
            )?;
            let writer = store
                .db
                .query_row("SELECT writer FROM computer", [], |row| row.get(0))?;
            Self {
                writer: Some(writer),
                ..store
            }
        };
        store.take_in()?;
        Ok(store)
    }

    /// Reads the decisions of an archive that is only read as they are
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

    fn with(db: Connection, journal: Journal, writer: Option<String>) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS computer (
                 one INTEGER PRIMARY KEY, writer TEXT NOT NULL);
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

    pub fn kept_holding(&self, text: &str) -> Result<Vec<Kept>> {
        let mut kept = Vec::new();
        let mut statement = self
            .db
            .prepare("SELECT doc, text FROM replaced ORDER BY doc")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?;
        for row in rows {
            let (doc, bytes) = row?;
            if contains(&bytes, text.as_bytes()) {
                kept.push(Kept::Replaced(doc, replaced_name(&bytes)));
            }
        }
        let mut statement = self
            .db
            .prepare("SELECT id, doc, text FROM proposals ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (id, doc, proposal) = row?;
            // A proposal holds either the text sent, as it is, or a passage as
            // JSON, and the text sent can itself look like JSON.
            if contains(proposal.as_bytes(), text.as_bytes()) || json_holds(&proposal, text) {
                kept.push(Kept::Proposal(id, doc));
            }
        }
        let mut statement = self.db.prepare(
            "SELECT key, input, response FROM receipts
             UNION ALL SELECT key, input, '{}' FROM started_saves",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut names = std::collections::BTreeSet::new();
        for row in rows {
            let (key, input, response) = row?;
            if contains(key.as_bytes(), text.as_bytes())
                || json_holds(&input, text)
                || json_holds(&response, text)
            {
                names.insert(retry_name(&key));
            }
        }
        kept.extend(names.into_iter().map(Kept::Retry));
        Ok(kept)
    }

    /// The documents whose recorded topics or tags hold the text, rejected
    /// ones included, and None for each pending suggestion that holds it.
    pub fn names_holding(&self, text: &str) -> Result<Vec<Option<String>>> {
        let mut found = Vec::new();
        let mut statement = self
            .db
            .prepare("SELECT DISTINCT doc, value FROM facets ORDER BY doc")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (doc, value) = row?;
            if contains(value.as_bytes(), text.as_bytes()) && !found.contains(&Some(doc.clone())) {
                found.push(Some(doc));
            }
        }
        let mut statement = self
            .db
            .prepare("SELECT body FROM suggestions WHERE state = 'pending'")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        for row in rows {
            if json_holds(&row?, text) {
                found.push(None);
            }
        }
        Ok(found)
    }

    /// False when nothing of the kind is kept.
    pub fn erase_kept(&self, kept: &Kept) -> Result<bool> {
        let erased = match kept {
            Kept::Replaced(doc, name) => match self.replaced(doc)? {
                Some(bytes) if replaced_name(&bytes) == *name => self
                    .db
                    .execute("DELETE FROM replaced WHERE doc = ?1", [doc])?,
                _ => 0,
            },
            Kept::Proposal(id, _) => self
                .db
                .execute("DELETE FROM proposals WHERE id = ?1", [id])?,
            Kept::Retry(name) => {
                let mut statement = self
                    .db
                    .prepare("SELECT key FROM receipts UNION SELECT key FROM started_saves")?;
                let keys = statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let mut erased = 0;
                for key in keys.iter().filter(|key| retry_name(key) == *name) {
                    erased += self
                        .db
                        .execute("DELETE FROM receipts WHERE key = ?1", [key])?;
                    erased += self
                        .db
                        .execute("DELETE FROM started_saves WHERE key = ?1", [key])?;
                }
                erased
            }
        };
        Ok(erased > 0)
    }

    /// Empties the write-ahead log, which still holds what was erased. A
    /// process that uses the store at this moment keeps it, and the next
    /// one empties it.
    pub fn finish_erasure(&self) -> Result<()> {
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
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
