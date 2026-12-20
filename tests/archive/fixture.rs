use akasha_archive::{Archive, Paths};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub archive: Archive,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let archive = Archive::open(Self::paths_in(dir.path())).unwrap();
        Self { dir, archive }
    }

    pub fn paths_in(dir: &Path) -> Paths {
        Paths::new(dir.join("akasha"), dir.join("home"))
    }

    pub fn root(&self) -> PathBuf {
        self.component().join("data")
    }

    /// The folder of Archive below the directory of Akasha.
    pub fn component(&self) -> PathBuf {
        self.dir.path().join("akasha").join("archive")
    }

    pub fn index(&mut self) -> PathBuf {
        let status = self.ok("status", json!({}));
        PathBuf::from(status["index_dir"].as_str().unwrap()).join("index.sqlite3")
    }

    pub fn reopen(&mut self) {
        self.archive = Archive::open(Self::paths_in(self.dir.path())).unwrap();
    }

    pub fn lose_index(mut self) -> Self {
        let index = self.index();
        let Self { dir, archive } = self;
        // Windows refuses to delete the index while the archive holds it open.
        drop(archive);
        let paths = Self::paths_in(dir.path());
        std::fs::remove_dir_all(index.parent().unwrap()).unwrap();
        let archive = Archive::open(paths).unwrap();
        Self { dir, archive }
    }

    pub fn call(&mut self, op: &str, request: Value) -> Value {
        self.archive.handle(op, request)
    }

    pub fn ok(&mut self, op: &str, request: Value) -> Value {
        let response = self.call(op, request.clone());
        assert!(
            response.get("error").is_none(),
            "{op} {request} failed: {response}"
        );
        response
    }

    pub fn error_code(&mut self, op: &str, request: Value) -> String {
        let response = self.call(op, request);
        response["error"]["code"]
            .as_str()
            .unwrap_or_else(|| panic!("expected an error, got {response}"))
            .to_string()
    }

    pub fn save(&mut self, key: &str, text: &str, hints: Value) -> Value {
        let mut request = json!({ "key": key, "text": text });
        if let Value::Object(map) = hints {
            for (k, v) in map {
                request[k] = v;
            }
        }
        self.ok("save", request)
    }

    pub fn read_file(&self, response: &Value) -> String {
        std::fs::read_to_string(response["path"].as_str().unwrap()).unwrap()
    }

    pub fn relative(&self, response: &Value) -> String {
        response["relative_path"].as_str().unwrap().to_string()
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn references(results: &Value) -> Vec<String> {
    results["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["reference"].as_str().unwrap().to_string())
        .collect()
}
