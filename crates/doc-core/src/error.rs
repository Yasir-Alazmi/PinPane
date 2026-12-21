use std::path::PathBuf;
use thiserror::Error;

/// Unified error type across all PinPane document engines and security gates.
#[derive(Debug, Error)]
pub enum DocError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("unsupported or unknown document format: {extension}")]
    UnsupportedFormat { extension: String },

    #[error("archive rejected by security policy: {reason}")]
    ArchiveBomb { reason: String },

    #[error("unsafe path traversal detected in archive entry: {entry}")]
    PathTraversal { entry: String },

    #[error("symbolic link rejected inside untrusted archive: {entry}")]
    SymlinkEntry { entry: String },

    #[error("corrupted or unreadable document: {detail}")]
    CorruptedDocument { detail: String },

    #[error("render operation superseded or cancelled")]
    RenderCancelled,

    #[error("cache entry size ({entry_bytes} B) exceeds total cache budget ({max_bytes} B)")]
    CacheEntryTooLarge { entry_bytes: usize, max_bytes: usize },

    #[error("file is locked by another process: {path}")]
    FileLocked { path: PathBuf },

    #[error("file was modified externally on disk: {path}")]
    ExternalConflict { path: PathBuf },

    #[error("content contains characters unsupported by encoding: {encoding}")]
    EncodingLoss { encoding: String },

    #[error("document not found: {id}")]
    NotFound { id: String },

    #[error("engine failure: {detail}")]
    EngineFailure { detail: String },
}

pub type DocResult<T> = Result<T, DocError>;
