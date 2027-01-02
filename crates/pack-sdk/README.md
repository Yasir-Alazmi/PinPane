# pack-sdk

## Overview
Shared contract between the PinPane core and its external pack programs. It defines pack ids, the protocol version, JSON request/response types, and pack status and manifest types. It also has helpers for Office cache keys, SHA-256 checks, platform keys and binary names. It does not start processes, download packs or transport messages. Unsafe code is forbidden. It depends on blake3, serde, serde_json, sha2 and thiserror. [src/lib.rs:pack_sdk] [Cargo.toml:dependencies]

Citations are `[file:symbol]`, relative to this folder.

## License
[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, so anyone can build an add-on, open or closed. PinPane itself installs only add-ons from the catalog the project signs. The rest of PinPane stays AGPL-3.0-only, so this crate must not depend on another PinPane crate. [Cargo.toml:license]

## Interface
- PROTOCOL_VERSION (currently 1) and three pack id constants: text-editor, office-engine and pdf-editor. [src/lib.rs:PROTOCOL_VERSION] [src/lib.rs:TEXT_EDITOR_PACK_ID] [src/lib.rs:OFFICE_PACK_ID] [src/lib.rs:PDF_EDITOR_PACK_ID]
- PackRequest and PackMethod: numeric id plus a flattened method/params call. Methods are Handshake, OfficeInspect, OfficeConvertToPdf, OfficeExtractText, PdfEdit, PdfExtract and Shutdown. [src/lib.rs:PackRequest] [src/lib.rs:PackMethod]
- PdfEditOp: one change to a PDF; PdfEdit carries the whole ordered list and never changes its source. PdfPart names pages to write as a new file. PdfField and PdfEditResult describe the result. [src/lib.rs:PdfEditOp] [src/lib.rs:PdfPart] [src/lib.rs:PdfField] [src/lib.rs:PdfEditResult]
- PackResponse and PackRpcError: reply with id, ok flag, optional JSON result and optional code/message error, built by success() and err(). [src/lib.rs:PackResponse::success] [src/lib.rs:PackResponse::err] [src/lib.rs:PackRpcError]
- PackHandshake: a pack's id, version, protocol version, capabilities and supported extensions. [src/lib.rs:PackHandshake]
- Pack status and progress types: PackStatusInfo, PackKind, PackRuntimeState, PackProgressEvent and PackProgressPhase. [src/lib.rs:PackStatusInfo] [src/lib.rs:PackKind] [src/lib.rs:PackRuntimeState] [src/lib.rs:PackProgressEvent] [src/lib.rs:PackProgressPhase]
- PacksManifest, RemotePackEntry and RemotePackArtifact: release manifest with per-platform URL, SHA-256, sizes and binary name. find_pack returns the first entry with a given id. An entry can carry a guide with pictures and samples per language; for_locale picks the one to use. [src/lib.rs:PacksManifest::find_pack] [src/lib.rs:RemotePackGuide] [src/lib.rs:for_locale] [src/lib.rs:RemotePackEntry] [src/lib.rs:RemotePackArtifact]
- Office types and cache helpers: OfficeConvertConfig (hidden slides off and 'latin' script by default), OfficeConvertResult, OfficeExtractTextResult, office_cache_key_for_path and office_cached_pdf_path (<key>.pdf). [src/lib.rs:OfficeConvertConfig] [src/lib.rs:OfficeConvertResult] [src/lib.rs:OfficeExtractTextResult] [src/lib.rs:office_cache_key_for_path] [src/lib.rs:office_cached_pdf_path]
- compute_sha256_hex and verify_sha256_hex: hash a file, or check it against an expected digest; failures use PackSdkError (Io, Sha256Mismatch, InvalidDigest). [src/lib.rs:compute_sha256_hex] [src/lib.rs:verify_sha256_hex] [src/lib.rs:PackSdkError]
- current_platform_key returns a compile-time key such as windows-x86_64, or 'unknown'; platform_binary_name appends .exe on Windows when missing. [src/lib.rs:current_platform_key] [src/lib.rs:platform_binary_name]

## Invariants
- The core and packs exchange these types as JSON, so camelCase names and the 'method'/'params' tags must stay stable. PackMethod's enum-level rename covers only variant names, so each multi-word field there needs its own explicit rename. [src/lib.rs:PackMethod] [src/lib.rs:PackRequest]
- This crate carries protocol versions but never compares them. Callers must check handshake and manifest versions against PROTOCOL_VERSION. [src/lib.rs:PROTOCOL_VERSION] [src/lib.rs:PackHandshake] [src/lib.rs:RemotePackEntry]
- Every OfficeConvertConfig option must be fed into the cache key along with content, size and mtime; an omitted option would let different conversions share a cached PDF. [src/lib.rs:office_cache_key_for_path] [src/lib.rs:OfficeConvertConfig]
- Expected digests must be 64 hex characters after trimming, in either case. Callers must treat any verify_sha256_hex error as an unverified file. [src/lib.rs:verify_sha256_hex]

## Side Effects
- Building an Office cache key reads file metadata and streams the whole file from disk. [src/lib.rs:office_cache_key_for_path]
- Computing a SHA-256 digest reads the whole file in chunks of up to 64 KiB; verification does the same once the expected digest passes its format check. [src/lib.rs:compute_sha256_hex] [src/lib.rs:verify_sha256_hex]

## Verification
- Run: `cargo test -p pack-sdk`
