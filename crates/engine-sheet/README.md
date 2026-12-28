# engine-sheet

## Overview
Reads workbooks through calamine and CSV/TSV through the csv crate, returning document metadata and row windows as strings, with or without a bounded in-memory cache. It also decodes CSV bytes, detects Arabic/Hebrew text, and serializes rows to Markdown, CSV and XLSX bytes. It never writes a file. [src/lib.rs:read_sheet_window] [src/lib.rs:SheetReadCache] [src/lib.rs:rows_to_markdown] [src/lib.rs:sheets_to_xlsx]

Citations are `[file:symbol]`, relative to this folder.

## Interface
- SheetReadCache: new() and evict_doc(doc_id); holds parsed sheets behind an RwLock [src/lib.rs:SheetReadCache] [src/lib.rs:SheetReadCache::new] [src/lib.rs:SheetReadCache::evict_doc]
- inspect_spreadsheet_cached(cache, doc_id, path) -> DocResult<DocumentMeta>: returns metadata and tries to cache the CSV or the first worksheet [src/lib.rs:inspect_spreadsheet_cached]
- read_sheet_window_cached(cache, doc_id, path, sheet_name, start_row, limit) -> DocResult<SheetWindow>: returns a row slice, parsing the whole sheet on a miss [src/lib.rs:read_sheet_window_cached]
- inspect_spreadsheet(doc_id, path) -> DocResult<DocumentMeta>: uncached metadata, using a 20-row sample for the right-to-left hint [src/lib.rs:inspect_spreadsheet]
- read_sheet_window(path, sheet_name, start_row, limit) -> DocResult<SheetWindow>: uncached row window; a missing or empty sheet name selects the first sheet [src/lib.rs:read_sheet_window]
- decode_csv_bytes(&[u8]) -> String: strips a UTF-8 BOM, tries UTF-8, then falls back to Windows-1256 [src/lib.rs:decode_csv_bytes]
- contains_arabic_or_hebrew(&str) -> bool: checks U+0590 to U+06FF and U+0750 to U+077F [src/lib.rs:contains_arabic_or_hebrew]
- rows_to_markdown(&[Vec<String>]) -> String: treats the first row as the header and escapes pipes; empty input gives an empty string [src/lib.rs:rows_to_markdown]
- rows_to_csv(rows, delimiter) and sheets_to_xlsx(named sheets): serialize rows for conversion; CSV and TSV carry a BOM and CRLF line ends so Excel reads Arabic correctly, and sheet names are made acceptable to Excel [src/lib.rs:rows_to_csv] [src/lib.rs:sheets_to_xlsx]
- exact_number(&str) -> Option<f64>: the number a text stands for, only if writing it back gives the same text [src/lib.rs:exact_number]

## Invariants
- Call check_archive on XLSX and ODS files before any parser opens them. ODS has its own size limits and no ratio limit. The cached read asks the cache first, so scrolling does not check the archive again [src/lib.rs:check_archive] [src/lib.rs:ODS_POLICY] [src/lib.rs:read_sheet_window_cached]
- A cache hit must match doc_id, sheet name and path, and its fingerprint must still match the file on disk. A mismatch or failed check drops the entry [src/lib.rs:SheetReadCache::get_valid]
- Capture the fingerprint before reading the file, so a change made during parsing is not recorded as current [src/lib.rs:load_csv_cached] [src/lib.rs:load_workbook_sheet_cached]
- Keep the cache within 6 sheets and 48 MiB of estimated size, evicting the oldest inserted first. Hits do not refresh an entry's position, and a sheet over 48 MiB is never cached, so it is reparsed on each read [src/lib.rs:MAX_CACHED_SHEETS] [src/lib.rs:MAX_CACHED_SHEET_BYTES] [src/lib.rs:SheetReadCache::insert]
- Callers must evict a document when its tab closes or reloads [src/lib.rs:SheetReadCache::evict_doc]
- Do not treat cached and uncached windows as identical: cached reads clamp start_row to the row count and compute the right-to-left hint from the whole sheet; uncached reads echo start_row and check only the returned rows [src/lib.rs:slice_entry_window] [src/lib.rs:read_workbook_window] [src/lib.rs:read_csv_window]
- CSV and TSV always report one sheet named "CSV" and ignore the requested sheet name. Their page_count is the row count (minimum 1), while a workbook's is its sheet count [src/lib.rs:load_csv_cached] [src/lib.rs:read_sheet_window] [src/lib.rs:inspect_spreadsheet]

## Side Effects
- Reads spreadsheet files and their metadata from disk; a CSV read loads the whole file into memory even for a small window [src/lib.rs:inspect_spreadsheet] [src/lib.rs:read_csv_window] [src/lib.rs:read_workbook_window]
- Adds, replaces and evicts entries in the caller's SheetReadCache; a poisoned lock is silently treated as a miss or no-op [src/lib.rs:SheetReadCache::insert] [src/lib.rs:SheetReadCache::get_valid] [src/lib.rs:SheetReadCache::evict_doc]
- Re-checks the file on disk through FileFingerprint for each matching cache entry, so a cache hit still touches the filesystem (delegated to doc-core) [src/lib.rs:SheetReadCache::get_valid]

## Verification
- Run: `cargo test -p engine-sheet`
