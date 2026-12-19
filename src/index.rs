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

const LAYOUT: i64 = 1;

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

fn stem(link_path: &str) -> &str {
    link_path.rsplit('/').next().unwrap_or(link_path)
}

fn quoted(term: &str) -> String {
    format!("\"{}\"", term.replace('"', "\"\""))
}

impl Index {
    pub fn open(dir: &Path) -> Result<Self> {
        create_private_dir(dir)?;
        let db = Connection::open(dir.join("index.sqlite3"))?;
        let layout: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if layout != LAYOUT {
            // The records hold everything the index does, so an index with
            // another layout is dropped and the next scan fills a new one.
            db.execute_batch(&format!(
                "BEGIN IMMEDIATE;
                 DROP TABLE IF EXISTS docs; DROP TABLE IF EXISTS sections;
                 DROP TABLE IF EXISTS links; DROP TABLE IF EXISTS state;
                 PRAGMA user_version = {LAYOUT};
                 COMMIT;"
            ))?;
        }
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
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
        let link_path = text::link_name(path);
        let tx = self.db.unchecked_transaction()?;
        self.forget_in(&tx, id)?;
        tx.execute("DELETE FROM docs WHERE path = ?1", [path])?;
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

    /// The only document a `[[name]]` link can mean. One that fits several
    /// means none of them: picking one would be a guess.
    fn path_named(&self, name: &str) -> Result<Option<String>> {
        let column = if name.contains('/') {
            "link_path"
        } else {
            "stem"
        };
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT path FROM docs WHERE {column} = ?1 LIMIT 2"
        ))?;
        let mut paths = statement
            .query_map([name], |row| row.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(if paths.len() == 1 { paths.pop() } else { None })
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
