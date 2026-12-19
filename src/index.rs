use crate::error::Result;
use crate::paths::create_private_dir;
use crate::text::{self, normalize};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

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

pub(crate) struct Index {
    db: Connection,
}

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

fn quoted(term: &str) -> String {
    format!("\"{}\"", term.replace('"', "\"\""))
}

impl Index {
    pub fn open(dir: &Path) -> Result<Self> {
        create_private_dir(dir)?;
        let db = Connection::open(dir.join("index.sqlite3"))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS docs (
                 id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, version TEXT NOT NULL,
                 title TEXT NOT NULL, front TEXT, body TEXT NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS sections USING fts5(
                 norm, doc UNINDEXED, heading UNINDEXED, original UNINDEXED,
                 tokenize = 'trigram');
             CREATE TABLE IF NOT EXISTS links (src TEXT NOT NULL, raw TEXT NOT NULL, target TEXT);
             CREATE INDEX IF NOT EXISTS links_src ON links (src);
             CREATE INDEX IF NOT EXISTS links_target ON links (target);
             CREATE TABLE IF NOT EXISTS ambiguous (path TEXT PRIMARY KEY, id TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS removed (id TEXT PRIMARY KEY, path TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        Ok(Self { db })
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
        let tx = self.db.unchecked_transaction()?;
        self.forget_in(&tx, id)?;
        tx.execute("DELETE FROM docs WHERE path = ?1", [path])?;
        tx.execute("DELETE FROM removed WHERE id = ?1", [id])?;
        tx.execute(
            "INSERT INTO docs (id, path, version, title, front, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                path,
                text::sha256_hex(bytes),
                title,
                parsed.front,
                parsed.body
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
        tx.commit()?;
        Ok(())
    }

    fn forget_in(&self, db: &Connection, id: &str) -> Result<()> {
        db.execute("DELETE FROM docs WHERE id = ?1", [id])?;
        db.execute("DELETE FROM sections WHERE doc = ?1", [id])?;
        db.execute("DELETE FROM links WHERE src = ?1", [id])?;
        Ok(())
    }

    pub fn remove(&self, id: &str, path: &str) -> Result<()> {
        self.forget_in(&self.db, id)?;
        self.db.execute(
            "INSERT OR REPLACE INTO removed (id, path) VALUES (?1, ?2)",
            [id, path],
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

    pub fn links_from(&self, id: &str) -> Result<Vec<Link>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT raw, target FROM links WHERE src = ?1 ORDER BY rowid")?;
        let rows = statement.query_map([id], |row| {
            Ok(Link {
                raw: row.get(0)?,
                target: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn linking_to(&self, path: &str) -> Result<Vec<String>> {
        let mut statement = self.db.prepare_cached(
            "SELECT DISTINCT links.src FROM links JOIN docs ON docs.id = links.src
             WHERE links.target = ?1 ORDER BY docs.path",
        )?;
        let rows = statement.query_map([path], |row| row.get(0))?;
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

    pub fn clear_ambiguous(&self, path: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM ambiguous WHERE path = ?1", [path])?;
        Ok(())
    }
}
