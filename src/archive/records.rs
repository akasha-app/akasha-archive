//! The archives of other secretaries, beside the own one.
use super::{Archive, Collection, Request};
use crate::error::{ArchiveError, Result};
use crate::paths::{Paths, own_private_dir};
use crate::records::{Settings, cited, index_of, prune};
use serde_json::{Value, json};

struct Other {
    name: String,
    paths: Paths,
    state: State,
}

enum State {
    /// No request needed it yet.
    Closed,
    Unreadable,
    Open {
        collection: Box<Collection>,
        /// Whether every file in it could be read.
        whole: bool,
    },
}

/// What `records.json` says, and the archives read so far.
pub(super) struct Records {
    own: Option<String>,
    /// Every other record, also those without an archive to read.
    names: Vec<String>,
    others: Vec<Other>,
}

impl Records {
    pub fn new(settings: Settings, own: &Paths) -> Result<Self> {
        let names = settings.read.keys().cloned().collect();
        let others: Vec<Other> = settings
            .read
            .into_iter()
            .filter_map(|(name, folders)| {
                let folder = folders.archive?;
                Some(Other {
                    paths: Paths::new(index_of(own, &name, &folder), folder),
                    name,
                    state: State::Closed,
                })
            })
            .collect();
        let keep = others.iter().map(|o| o.paths.data_dir().to_path_buf());
        prune(own, &keep.collect())?;
        if !others.is_empty() {
            own_private_dir(&own.records_dir())?;
        }
        Ok(Self {
            own: settings.name,
            names,
            others,
        })
    }

    /// Reads what a request for this record needs, once per command.
    fn open(&mut self, record: Option<&str>) -> Result<()> {
        for other in &mut self.others {
            let wanted = record.is_none_or(|name| name == other.name);
            if wanted && matches!(other.state, State::Closed) {
                other.state = match Collection::follow(&other.name, other.paths.clone())? {
                    Some((collection, whole)) => State::Open {
                        collection: Box::new(collection),
                        whole,
                    },
                    None => State::Unreadable,
                };
            }
        }
        Ok(())
    }

    fn cited<'a>(&'a self, reference: &'a str) -> Option<(&'a str, &'a str)> {
        self.own
            .iter()
            .chain(self.others.iter().map(|other| &other.name))
            .find_map(|name| Some((name.as_str(), cited(name, reference)?)))
    }

    /// Refuses a change that names a record other than the own one, or a
    /// document by the form in which those of another record are cited.
    pub fn refuse_foreign(&self, request: &Request) -> Result<()> {
        let is_foreign = |reference: &str| {
            let mut names = self.names.iter();
            names.any(|name| cited(name, reference).is_some())
        };
        if let Some(record) = request.str("record")?
            && self.own.as_deref() != Some(record)
        {
            return Err(ArchiveError::ForeignRecord);
        }
        for key in ["reference", "original", "related", "pair", "references"] {
            let named = match request.0.get(key) {
                Some(Value::Array(items)) => items.as_slice(),
                Some(one) => std::slice::from_ref(one),
                None => &[],
            };
            if named.iter().filter_map(Value::as_str).any(is_foreign) {
                return Err(ArchiveError::ForeignRecord);
            }
        }
        for key in ["sources", "parts"] {
            for part in request
                .0
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Value::Object(part) = part {
                    self.refuse_foreign(&Request(part.clone()))?;
                }
            }
        }
        Ok(())
    }
}

impl Archive {
    /// Reads the other archives a request for this record needs.
    pub(super) fn read_records(&mut self, record: Option<&str>) -> Result<()> {
        self.records.open(record)
    }

    /// The opened archives a request concerns, the own one first.
    pub(super) fn collections(&self, record: Option<&str>) -> Result<Vec<&Collection>> {
        if record.is_some() {
            return Ok(vec![self.collection(record)?]);
        }
        let others = self.records.others.iter().filter_map(|o| match &o.state {
            State::Open { collection, .. } => Some(&**collection),
            _ => None,
        });
        Ok(std::iter::once(&self.own).chain(others).collect())
    }

    /// One archive that was opened before. Without a name it is the own one.
    pub(super) fn collection(&self, record: Option<&str>) -> Result<&Collection> {
        let Some(name) = record.filter(|name| self.records.own.as_deref() != Some(name)) else {
            return Ok(&self.own);
        };
        let mut others = self.records.others.iter();
        let other = others
            .find(|other| other.name == name)
            .ok_or(ArchiveError::UnknownRecord)?;
        match &other.state {
            State::Open { collection, .. } => Ok(collection),
            _ => Err(ArchiveError::UnreadableRecord),
        }
    }

    /// The record a request starts from, opened, and the request in the
    /// terms of that record. A reference can name its record itself.
    pub(super) fn start(&mut self, request: &Request) -> Result<(Option<String>, Request)> {
        let mut record = request.str("record")?.map(str::to_string);
        let mut inner = Request(request.0.clone());
        if let Some(reference) = request.str("reference")?
            && let Some((name, id)) = self.records.cited(reference)
        {
            inner.0.insert("reference".into(), json!(id));
            record = Some(name.to_string());
        }
        if record.is_some() {
            self.records.open(record.as_deref())?;
        }
        Ok((record, inner))
    }

    /// As `start`, for a request whose whole answer comes from one record.
    pub(super) fn only(&mut self, request: &Request) -> Result<(Option<String>, Request)> {
        let (start, inner) = self.start(request)?;
        match request.str("record")? {
            Some(record) if start.as_deref() != Some(record) => Err(ArchiveError::UnknownReference),
            _ => Ok((start, inner)),
        }
    }

    /// Says which of the records asked for the answer lacks, in whole or in
    /// part.
    pub(super) fn report_unreadable(&self, record: Option<&str>, response: &mut Value) {
        let lacking: Vec<&str> = self
            .records
            .others
            .iter()
            .filter(|other| record.is_none_or(|name| name == other.name))
            .filter(|other| {
                matches!(
                    other.state,
                    State::Unreadable | State::Open { whole: false, .. }
                )
            })
            .map(|other| other.name.as_str())
            .collect();
        if !lacking.is_empty() {
            response["unreadable_records"] = json!(lacking);
        }
    }
}
