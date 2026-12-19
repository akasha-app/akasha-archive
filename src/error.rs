use serde_json::{Value, json};

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("no document has this reference or path")]
    UnknownReference,
    #[error("the document was removed")]
    Removed,
    #[error("the document is in the trash")]
    Trashed,
    #[error("the trash holds no document with this reference")]
    NotInTrash,
    #[error("several files carry this identity")]
    AmbiguousCopy,
    #[error("the file cannot be read")]
    Unreadable,
    #[error("the request key was used with different input")]
    KeyReused,
    #[error("the passage does not occur in the version read")]
    PassageMissing,
    #[error("the passage occurs more than once in the version read")]
    PassageNotUnique,
    #[error("semantic search is not available")]
    SemanticUnavailable,
    #[error("malformed request: {0}")]
    Malformed(String),
    #[error("invalid destination: {0}")]
    InvalidDestination(String),
    #[error("invalid configuration: {0}")]
    Configuration(String),
    #[error("a document of another record can only be changed by its own secretary")]
    ForeignRecord,
    #[error("no documents are read from a record of this name")]
    UnknownRecord,
    #[error("the archive of the other record cannot be read")]
    UnreadableRecord,
    #[error("an edited skill is already there")]
    SkillConflict,
    #[error("installing the skill failed: {0}")]
    Install(std::io::Error),
    #[error("storage failed: {0}")]
    Storage(#[from] rusqlite::Error),
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
}

impl ArchiveError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownReference => "unknown_reference",
            Self::Removed => "removed",
            Self::Trashed => "trashed",
            Self::NotInTrash => "not_in_trash",
            Self::AmbiguousCopy => "ambiguous_copy",
            Self::Unreadable => "unreadable",
            Self::KeyReused => "key_reused",
            Self::PassageMissing => "passage_missing",
            Self::PassageNotUnique => "passage_not_unique",
            Self::SemanticUnavailable => "semantic_unavailable",
            Self::Malformed(_) => "malformed_request",
            Self::InvalidDestination(_) => "invalid_destination",
            Self::Configuration(_) => "invalid_configuration",
            Self::ForeignRecord => "foreign_record",
            Self::UnknownRecord => "unknown_record",
            Self::UnreadableRecord => "unreadable_record",
            Self::SkillConflict => "skill_conflict",
            Self::Install(_) => "install_error",
            Self::Storage(_) => "storage_error",
            Self::Io(_) => "io_error",
        }
    }

    pub fn to_response(&self) -> Value {
        json!({ "error": { "code": self.code(), "message": self.to_string() } })
    }

    pub(crate) fn malformed(message: impl Into<String>) -> Self {
        Self::Malformed(message.into())
    }
}

pub type Result<T, E = ArchiveError> = std::result::Result<T, E>;
