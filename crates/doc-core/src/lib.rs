#![forbid(unsafe_code)]

pub mod archive_guard;
pub mod atomic;
pub mod cache;
pub mod edit;
pub mod error;
pub mod model;
pub mod text;

pub use archive_guard::{ArchivePolicy, ArchiveSummary, SafeArchiveGuard};
pub use atomic::{temp_path_unique_for, AtomicFileWriter, BackupPolicy, FileFingerprint};
pub use cache::{ByteLruCache, ByteSized, DEFAULT_FRAME_CACHE_BYTES};
pub use edit::{EditCapabilities, EditCapability, EditSessionMeta, EditSubFormat};
pub use error::{DocError, DocResult};
pub use model::{
    DocumentEngine, DocumentFormat, DocumentMeta, PageDimension, RenderRequest, RenderedFrame,
    SheetWindow,
};
pub use text::{
    DecodedTextDocument, LARGE_TEXT_WARNING_BYTES, LineEnding, MAX_EDITABLE_TEXT_BYTES,
    TextEncoding, canonical_path_draft_key, decode_text_bytes, encode_text_document,
};
