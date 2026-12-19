use crate::embedder::is_japanese;
use crate::error::Result;
use crate::paths::create_private_dir;
use crate::text::{self, normalize};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::fs::File;
use std::path::{Path, PathBuf};

pub(crate) struct Doc {
    pub id: String,
    pub path: String,
    pub version: String,
    pub title: String,
    pub front: Option<String>,
    pub body: String,
}

pub(crate) struct Hit {
    pub doc: String,
    pub heading: Vec<String>,
    pub norm: String,
    pub original: String,
}

pub(crate) struct Link {
    pub raw: String,
    pub target: Option<String>,
}

pub(crate) struct Passage {
    pub heading: Vec<String>,
    pub text: String,
}

/// The vector of one passage.
pub(crate) struct Embedded {
    pub passage: i64,
    pub doc: String,
    pub japanese: bool,
    pub vector: Vec<f32>,
}

pub(crate) struct Pending {
    pub key: String,
    pub input: String,
}

/// Sets the sentences a comparison needs apart from the passages, whose
/// vectors go when no document holds them any more.
const ORDINARY_KEY: &str = "ordinary-";

impl Pending {
    pub fn ordinary(sentence: &str) -> Self {
        Self {
            key: format!("{ORDINARY_KEY}{}", text::sha256_hex(sentence.as_bytes())),
            input: sentence.to_string(),
        }
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    let chunks = bytes.as_chunks::<4>().0;
    chunks.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

pub(crate) struct Index {
    db: Connection,
    turns: PathBuf,
}

const LAYOUT: i64 = 3;

const DOC_COLUMNS: &str = "id, path, version, title, front, body";

fn doc_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Doc> {
    Ok(Doc {
        id: row.get(0)?,
        path: row.get(1)?,
        version: row.get(2)?,
        title: row.get(3)?,
        front: row.get(4)?,
        body: row.get(5)?,
    })
}

fn hit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Hit> {
    let heading: String = row.get(2)?;
    Ok(Hit {
        doc: row.get(0)?,
        norm: row.get(1)?,
        heading: serde_json::from_str(&heading).unwrap_or_default(),
        original: row.get(3)?,
    })
}

/// What the model reads before a passage, which alone can leave out what
/// it is about.
fn context(title: &str, heading: &[String]) -> String {
    let mut path: Vec<&str> = heading.iter().map(String::as_str).collect();
    if path.first() != Some(&title) {
        path.insert(0, title);
    }
    path.join(" > ")
}

fn embedding_input(context: &str, text: &str) -> String {
    format!("{context}\n{}", text.trim())
}

fn stem(link_path: &str) -> &str {
    link_path.rsplit('/').next().unwrap_or(link_path)
}

fn quoted(term: &str) -> String {
    format!("\"{}\"", term.replace('"', "\"\""))
}

fn layout(db: &Connection) -> Result<i64> {
    Ok(db.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

impl Index {
    pub fn open(dir: &Path) -> Result<Self> {
        create_private_dir(dir)?;
        let db = Connection::open(dir.join("index.sqlite3"))?;
        // Without secure deletion the text of an erased document stays in
        // the file until something else happens to be written over it.
        db.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA secure_delete = ON;")?;
        let index = Self {
            db,
            turns: dir.join("scan.lock"),
        };
        if !index.is_ready()? {
            // SQLite does not wait for another connection that changes the
            // journal mode, it fails at once.
            let _turn = index.turn();
            index.prepare()?;
        }
        Ok(index)
    }

    fn is_ready(&self) -> Result<bool> {
        let mode: String = self
            .db
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode == "wal" && layout(&self.db)? == LAYOUT)
    }

    fn prepare(&self) -> Result<()> {
        self.db.execute_batch("PRAGMA journal_mode = WAL;")?;
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        // Another command may have made the tables in the meantime, and
        // filled them.
        if layout(&tx)? != LAYOUT {
            Self::lay_out(&tx)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The records hold everything the index does, so an index with another
    /// layout is dropped and the next scan fills a new one.
    fn lay_out(db: &Connection) -> Result<()> {
        db.execute_batch(&format!(
            "DROP TABLE IF EXISTS docs; DROP TABLE IF EXISTS sections;
             DROP TABLE IF EXISTS links; DROP TABLE IF EXISTS state;
             DROP TABLE IF EXISTS passages;
             CREATE TABLE IF NOT EXISTS docs (
                 id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, version TEXT NOT NULL,
                 title TEXT NOT NULL, front TEXT, body TEXT NOT NULL,
                 stem TEXT NOT NULL, link_path TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS docs_stem ON docs (stem);
             CREATE INDEX IF NOT EXISTS docs_link_path ON docs (link_path);
             CREATE VIRTUAL TABLE IF NOT EXISTS sections USING fts5(
                 norm, doc UNINDEXED, heading UNINDEXED, original UNINDEXED,
                 tokenize = 'trigram');
             CREATE TABLE IF NOT EXISTS links (
                 src TEXT NOT NULL, raw TEXT NOT NULL, target TEXT, name TEXT);
             CREATE INDEX IF NOT EXISTS links_src ON links (src);
             CREATE INDEX IF NOT EXISTS links_target ON links (target);
             CREATE INDEX IF NOT EXISTS links_name ON links (name);
             CREATE TABLE IF NOT EXISTS passages (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, doc TEXT NOT NULL, heading TEXT NOT NULL,
                 text TEXT NOT NULL, context TEXT NOT NULL,
                 japanese INTEGER NOT NULL, key TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS passages_doc ON passages (doc);
             CREATE INDEX IF NOT EXISTS passages_key ON passages (key);
             CREATE TABLE IF NOT EXISTS vectors (
                 key TEXT PRIMARY KEY, model TEXT NOT NULL, vector BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS ambiguous (path TEXT PRIMARY KEY, id TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS removed (id TEXT PRIMARY KEY, path TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO sections (sections, rank) VALUES ('secure-delete', 1);
             PRAGMA user_version = {LAYOUT};"
        ))?;
        Ok(())
    }

    /// Waits until no other command scans for this index, and keeps others
    /// waiting until the file is dropped. Without turns, commands that start
    /// together each fill a new index and time out on the database. None
    /// where the file system has no locks.
    pub fn turn(&self) -> Option<File> {
        let file = File::create(&self.turns).ok()?;
        file.lock().ok()?;
        Some(file)
    }

    pub fn last_scan(&self) -> Result<Option<i64>> {
        let value: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM state WHERE key = 'last_scan'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.and_then(|v| v.parse().ok()))
    }

    pub fn set_last_scan(&self, at: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO state (key, value) VALUES ('last_scan', ?1)",
            [at.to_string()],
        )?;
        Ok(())
    }

    pub fn put(&self, id: &str, path: &str, bytes: &[u8]) -> Result<()> {
        let source = String::from_utf8_lossy(bytes);
        let parsed = text::parse(&source);
        let title = text::field(parsed.front, "title")
            .or_else(|| text::title(parsed.body))
            .unwrap_or_else(|| "Untitled".into());
        let link_path = text::link_name(path);
        // Not deferred: one that reads first fails at once, without waiting,
        // when another command writes in between.
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        // Only what is there: each call reads every section, which a first
        // scan would otherwise do for every document.
        let replaced = tx
            .prepare_cached("SELECT id FROM docs WHERE id = ?1 OR path = ?2")?
            .query_map([id, path], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for known in replaced {
            self.forget_in(&tx, &known)?;
        }
        tx.execute("DELETE FROM removed WHERE id = ?1", [id])?;
        tx.execute(
            "INSERT INTO docs (id, path, version, title, front, body, stem, link_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                path,
                text::sha256_hex(bytes),
                title,
                parsed.front,
                parsed.body,
                stem(&link_path),
                link_path
            ],
        )?;
        for section in text::sections(parsed.body) {
            tx.execute(
                "INSERT INTO sections (norm, doc, heading, original) VALUES (?1, ?2, ?3, ?4)",
                params![
                    normalize(&section.text),
                    id,
                    serde_json::to_string(&section.heading).unwrap_or_default(),
                    section.text
                ],
            )?;
            for passage in text::passages(&section.prose()) {
                let context = context(&title, &section.heading);
                let input = embedding_input(&context, &passage);
                tx.execute(
                    "INSERT INTO passages (doc, heading, text, context, japanese, key)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        id,
                        serde_json::to_string(&section.heading).unwrap_or_default(),
                        passage,
                        context,
                        is_japanese(&input),
                        text::sha256_hex(input.as_bytes())
                    ],
                )?;
            }
        }
        let dir = Path::new(path).parent().unwrap_or(Path::new(""));
        for raw in text::links(parsed.body) {
            let target =
                text::resolve_relative(dir, &raw).map(|p| p.to_string_lossy().replace('\\', "/"));
            tx.execute(
                "INSERT INTO links (src, raw, target) VALUES (?1, ?2, ?3)",
                params![id, raw, target],
            )?;
        }
        for name in text::named_links(parsed.body) {
            tx.execute(
                "INSERT INTO links (src, raw, name) VALUES (?1, ?2, ?3)",
                params![id, format!("[[{name}]]"), text::link_name(&name)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn forget_in(&self, db: &Connection, id: &str) -> Result<()> {
        db.execute("DELETE FROM docs WHERE id = ?1", [id])?;
        db.execute("DELETE FROM sections WHERE doc = ?1", [id])?;
        db.execute("DELETE FROM links WHERE src = ?1", [id])?;
        db.execute("DELETE FROM passages WHERE doc = ?1", [id])?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.forget_in(&self.db, id)?;
        // Not the path: it holds the title, which has to go with the text.
        self.db.execute(
            "INSERT OR REPLACE INTO removed (id, path) VALUES (?1, '')",
            [id],
        )?;
        Ok(())
    }

    pub fn is_removed(&self, id: &str) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT 1 FROM removed WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn doc(&self, id: &str) -> Result<Option<Doc>> {
        Ok(self
            .db
            .query_row(
                &format!("SELECT {DOC_COLUMNS} FROM docs WHERE id = ?1"),
                [id],
                doc_row,
            )
            .optional()?)
    }

    pub fn doc_at(&self, path: &str) -> Result<Option<Doc>> {
        Ok(self
            .db
            .query_row(
                &format!("SELECT {DOC_COLUMNS} FROM docs WHERE path = ?1"),
                [path],
                doc_row,
            )
            .optional()?)
    }

    pub fn docs(&self) -> Result<Vec<Doc>> {
        let mut statement = self
            .db
            .prepare(&format!("SELECT {DOC_COLUMNS} FROM docs ORDER BY path"))?;
        let rows = statement.query_map([], doc_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn count(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT count(*) FROM docs", [], |row| row.get(0))?)
    }

    pub fn all_sections(&self) -> Result<Vec<Hit>> {
        let mut statement = self
            .db
            .prepare("SELECT doc, norm, heading, original FROM sections ORDER BY rowid")?;
        let rows = statement.query_map([], hit_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn matching(&self, terms: &[String]) -> Result<Vec<Hit>> {
        let (long, short): (Vec<&String>, Vec<&String>) =
            terms.iter().partition(|t| t.chars().count() >= 3);
        let mut hits = Vec::new();
        if !long.is_empty() {
            let query = long
                .iter()
                .map(|t| quoted(t))
                .collect::<Vec<_>>()
                .join(" OR ");
            let mut statement = self.db.prepare_cached(
                "SELECT doc, norm, heading, original FROM sections WHERE sections MATCH ?1
                 ORDER BY rowid",
            )?;
            let rows = statement.query_map([query], hit_row)?;
            for row in rows {
                hits.push(row?);
            }
        }
        if !short.is_empty() {
            for hit in self.all_sections()? {
                let already = hits
                    .iter()
                    .any(|h| h.doc == hit.doc && h.original == hit.original);
                if !already && short.iter().any(|t| hit.norm.contains(t.as_str())) {
                    hits.push(hit);
                }
            }
        }
        Ok(hits)
    }

    /// How many passages the model has yet to read.
    pub fn pending(&self, model: &str) -> Result<usize> {
        let count: i64 = self.db.query_row(
            "SELECT count(DISTINCT key) FROM passages
             WHERE key NOT IN (SELECT key FROM vectors WHERE model = ?1)",
            [model],
            |row| row.get(0),
        )?;
        Ok(count as usize)
    }

    pub fn next_pending(
        &self,
        model: &str,
        doc: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Pending>> {
        let mut statement = self.db.prepare_cached(
            "SELECT key, context, text FROM passages
             WHERE key NOT IN (SELECT key FROM vectors WHERE model = ?1)
               AND (?2 IS NULL OR doc = ?2)
             GROUP BY key ORDER BY min(id) LIMIT ?3",
        )?;
        let rows = statement.query_map(params![model, doc, limit as i64], |row| {
            let (context, text): (String, String) = (row.get(1)?, row.get(2)?);
            Ok(Pending {
                key: row.get(0)?,
                input: embedding_input(&context, &text),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn keep_vectors(
        &self,
        model: &str,
        passages: &[Pending],
        vectors: &[Vec<f32>],
    ) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for (passage, vector) in passages.iter().zip(vectors) {
            let bytes: Vec<u8> = vector.iter().flat_map(|x| x.to_le_bytes()).collect();
            tx.execute(
                "INSERT OR REPLACE INTO vectors (key, model, vector) VALUES (?1, ?2, ?3)",
                params![passage.key, model, bytes],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn forget_unused_vectors(&self) -> Result<()> {
        self.db.execute(
            "DELETE FROM vectors WHERE key NOT IN (SELECT key FROM passages)
             AND key NOT GLOB ?1 || '*'",
            [ORDINARY_KEY],
        )?;
        Ok(())
    }

    /// Leaves nothing of a removed document on disk: neither its vectors nor
    /// the text that still waits in the write-ahead log. A process that uses
    /// the index at this moment keeps the log, and the next one empties it.
    pub fn finish_removals(&self) -> Result<()> {
        self.forget_unused_vectors()?;
        self.db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    pub fn vector(&self, model: &str, key: &str) -> Result<Option<Vec<f32>>> {
        Ok(self
            .db
            .query_row(
                "SELECT vector FROM vectors WHERE key = ?1 AND model = ?2",
                [key, model],
                |row| Ok(floats(row.get_ref(0)?.as_blob()?)),
            )
            .optional()?)
    }

    pub fn vectors(&self, model: &str, doc: Option<&str>) -> Result<Vec<Embedded>> {
        let mut statement = self.db.prepare_cached(
            "SELECT passages.id, passages.doc, vectors.vector, passages.japanese FROM passages
             JOIN vectors ON vectors.key = passages.key WHERE vectors.model = ?1
               AND (?2 IS NULL OR passages.doc = ?2)
             ORDER BY passages.id",
        )?;
        let rows = statement.query_map(params![model, doc], |row| {
            Ok(Embedded {
                passage: row.get(0)?,
                doc: row.get(1)?,
                japanese: row.get(3)?,
                vector: floats(row.get_ref(2)?.as_blob()?),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// None when another process changed the document since its vectors were
    /// read. An id is never used again for other text.
    pub fn passage(&self, id: i64) -> Result<Option<Passage>> {
        let found = self.db.query_row(
            "SELECT heading, text FROM passages WHERE id = ?1",
            [id],
            |row| {
                let heading: String = row.get(0)?;
                Ok(Passage {
                    heading: serde_json::from_str(&heading).unwrap_or_default(),
                    text: row.get(1)?,
                })
            },
        );
        Ok(found.optional()?)
    }

    pub fn links_from(&self, id: &str) -> Result<Vec<Link>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT raw, target, name FROM links WHERE src = ?1 ORDER BY rowid")?;
        let rows = statement.query_map([id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, Option<String>>(2)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (raw, target, name) = row?;
            let target = match name {
                Some(name) => self.path_named(&name)?,
                None => target,
            };
            found.push(Link { raw, target });
        }
        Ok(found)
    }

    fn paths_named(&self, name: &str) -> Result<Vec<String>> {
        let column = if name.contains('/') {
            "link_path"
        } else {
            "stem"
        };
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT path FROM docs WHERE {column} = ?1 LIMIT 2"
        ))?;
        let rows = statement.query_map([name], |row| row.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The only document a `[[name]]` link can mean. One that fits several
    /// means none of them: picking one would be a guess.
    pub fn path_named(&self, name: &str) -> Result<Option<String>> {
        let mut paths = self.paths_named(name)?;
        Ok(if paths.len() == 1 { paths.pop() } else { None })
    }

    pub fn is_named(&self, name: &str) -> Result<bool> {
        Ok(!self.paths_named(name)?.is_empty())
    }

    pub fn linking_to(&self, path: &str) -> Result<Vec<String>> {
        let link_path = text::link_name(path);
        let stem = stem(&link_path);
        let unique = |name: &str| self.path_named(name).map(|found| found.is_some());
        let mut statement = self.db.prepare_cached(
            "SELECT DISTINCT links.src FROM links JOIN docs ON docs.id = links.src
             WHERE links.target = ?1 OR (links.name = ?2 AND ?3) OR (links.name = ?4 AND ?5)
             ORDER BY docs.path",
        )?;
        let rows = statement.query_map(
            params![path, link_path, unique(&link_path)?, stem, unique(stem)?],
            |row| row.get(0),
        )?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn set_ambiguous(&self, entries: &[(String, String)]) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM ambiguous", [])?;
        for (path, id) in entries {
            tx.execute(
                "INSERT INTO ambiguous (path, id) VALUES (?1, ?2)",
                [path, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn ambiguous_at(&self, path: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT id FROM ambiguous WHERE path = ?1", [path], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn has_copies(&self, id: &str) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT 1 FROM ambiguous WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn clear_ambiguous(&self, path: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM ambiguous WHERE path = ?1", [path])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Barrier, mpsc};
    use std::time::Duration;

    #[test]
    fn one_command_at_a_time_scans_for_an_index() {
        let dir = tempfile::tempdir().unwrap();
        let first = Index::open(dir.path()).unwrap().turn().unwrap();
        let second = Index::open(dir.path()).unwrap();
        let (done, waiting) = mpsc::channel();
        std::thread::spawn(move || done.send(second.turn().is_some()));
        assert!(waiting.recv_timeout(Duration::from_millis(100)).is_err());
        drop(first);
        assert!(waiting.recv_timeout(Duration::from_secs(10)).unwrap());
    }

    #[test]
    fn commands_that_make_an_index_together_all_open_it() {
        for _ in 0..100 {
            let dir = tempfile::tempdir().unwrap();
            let together = Barrier::new(8);
            std::thread::scope(|scope| {
                for _ in 0..8 {
                    scope.spawn(|| {
                        together.wait();
                        Index::open(dir.path()).unwrap();
                    });
                }
            });
        }
    }
}
