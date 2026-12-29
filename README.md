<div align="center">
  <h1>PinPane</h1>
  <p><strong>Pin any document over your work. Preview instantly, edit safely — native in English &amp; Arabic.</strong></p>
  <p dir="rtl"><strong>ثبّت أي مستند فوق شغلك — معاينة فورية وتحرير آمن بالعربية والإنجليزية</strong></p>
  <p>PDF · PowerPoint · Excel · CSV · Word · Markdown · JSON/YAML/TOML · Images — Windows, macOS &amp; Linux</p>
  <p>
    <a href="#features">Features</a> ·
    <a href="#shortcuts">Shortcuts</a> ·
    <a href="#architecture">Architecture</a> ·
    <a href="#roadmap">Roadmap</a> ·
    <a href="#download">Download</a>
  </p>
  <!-- Paste your uploaded 15s hero.mp4 GitHub user-attachments URL on its own line below to enable autoplaying README video -->
</div>

---

**PinPane** is an open-source, ultra-fast floating document hub built in **Rust**, **Tauri v2**, and **Svelte 5**. Keep PDFs, spreadsheets, Office docs, images, Markdown, and JSON floating cleanly above your browser or IDE — read instantly with zero overhead, and opt into safe working-copy editing whenever you need to make a quick change.

## Features

### Floating Overlay & Focus Mastery
- **Always-on-Top (`Alt+Shift+T`):** Pin PinPane above browsers, editors, and fullscreen apps. Defaults **OFF** on first launch and remembers your preference across sessions.
- **Dynamic No-Activate (`WS_EX_NOACTIVATE`):** Click and scroll reference docs on Windows without stealing keyboard focus from your IDE or browser — automatically yields focus when you press `Ctrl+F` to search.
- **Ghost Click-Through (`Alt+Shift+G`):** Let mouse clicks pass straight through PinPane to the app underneath, signaled by an amber dashed frame and protected by a permanent System Tray anti-lockout toggle (`إيقاف وضع الشبح فورًا`).
- **Live Opacity (`20%–100%`):** Adjust transparency smoothly with `Ctrl+Alt+Wheel` or globally via `Alt+Shift+↑/↓` — even while Ghost Mode is active.
- **Window Presets & Bounds Memory:** Snap between Compact Floating (`420×560`), Side Right / Left (`50%`), Standard (`1120×760`), Maximized, and Fullscreen (`F11`). Remembers bounds safely across disconnected monitors (`WM_DPICHANGED` + off-screen recovery).
- **Lazy Session Restore:** Reopens previous tabs and viewports on launch while keeping background tabs idle until clicked.
- **Cross-Platform Windowing:**
  - **Windows:** `WS_EX_TOPMOST` + dynamic `WS_EX_NOACTIVATE` + Ghost Click-Through.
  - **macOS:** `NSPanel` floating overlay (`tauri-nspanel`) above Fullscreen Spaces.
  - **Linux:** X11 support + KWin/Hyprland Wayland window rules with graceful hotkey fallback.

### Multi-Format Instant Viewing (28 Extensions)
| Category | Extensions | Highlights |
| :--- | :--- | :--- |
| **PDF** | `.pdf` | Non-V8 PDFium binary streaming (`pinpane://`, zero Base64), 150 MiB byte-bounded LRU cache, Thumbnails sidebar, Continuous / Single / Grid modes, Fit Width / Page, Rotate `90°`, Hand Pan (`Space+drag`), Normal / Sepia / Night Invert paper modes |
| **Spreadsheets** | `.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods`, `.csv`, `.tsv` | Virtualized grid, Auto-RTL detection, Freeze Row 1, Dense / Comfy rows, Copy MD / CSV / Cell, live selection stats (`Count · Sum · Avg`) |
| **Office** | `.docx`, `.doc`, `.pptx`, `.ppt` | On-demand `office-engine` isolated sidecar pack (1-click install with SHA-256 verification); cached locally for instant reopening; legacy `.doc` / `.ppt` display extracted plain text |
| **Markdown** | `.md`, `.markdown` | Crisp rendered & raw views, Auto / RTL / LTR direction, `72ch` reading measure or Full Width, adjustable font size, one-click code copy |
| **Structured Text** | `.txt`, `.json`, `.toml`, `.yaml`, `.yml`, `.log`, `.ini`, `.conf` | Fast read mode with find & syntax-ready editing on demand |
| **Images** | `.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`, `.bmp` | Fit / `100%`, smooth zoom, Rotate `90°`, Flip H / V, Dark Check / Light Check / Solid backgrounds |

### Opt-In Safe Working-Copy Editing (`Ctrl+E`)
Read mode is always the fast default. Press `Ctrl+E` on Markdown, JSON, or text files to toggle editing with **zero Read-Mode overhead**:
- **Lazy-Loaded CodeMirror 6:** Adds `0 B` of editor payload when browsing in Read Mode.
- **Native BiDi Editing:** Arabic/mixed documents use `perLineTextDirection`, while JSON, YAML, and TOML stay forced-LTR for clean technical readability.
- **Markdown Workspace:** Split / Source / Preview views, interactive `- [ ]` task checkboxes, word wrap, undo/redo, and a full formatting bar (headings, bold, italic, strike, inline/block code, links, lists, quotes, tables).
- **JSON Validation & Formatting:** Live `Valid JSON` / `Invalid JSON` status badge, one-click **Format (Pretty)** & **Minify**, and **Jump to Error**.
- **Isolated Working Copy & 3-Way Save Dialog:** Edits stay in a safe working copy so the original file remains untouched until you choose:
  1. **Replace Original File** — atomic write with optional `.bak` backup protection.
  2. **Save As New File** — writes an independent file and switches the tab to it.
  3. **Export in Another Format** — exports a copy (e.g., `HTML` or `TXT`) without changing the active tab.
  *(Optional **Direct Save** mode is available in Settings.)*
- **Resilience & Encoding Protection:** Crash recovery drafts, external disk conflict detection (reload / overwrite / save copy), strict encoding handling (`UTF-8`, `BOM`, `UTF-16`, and `Windows-1256` Arabic recovery), `32 MB` full-buffer edit limit, binary NUL guard, and Windows file-lock detection.

### PDF Editing: Text, Forms, Signature, Redaction & Pages (Windows, optional add-on)
Install the **PDF editor** add-on (about 8 MB) from the **Add-ons** page, then press `Ctrl+E` on a PDF:
- **Text and pictures:** press a line to change its words, in Arabic or English, with the letters joined and vowel signs in place; drag a picture to move or resize it, or delete it. A line that cannot be rewritten exactly is left as it is, and PinPane says why.
- **Mark up:** highlight, underline, strike out, draw, sticky notes and text boxes, in Arabic and English.
- **Forms:** type into fields, tick boxes and pick from lists on the page itself, in Arabic and English. Scripts inside forms are not run.
- **Signature:** draw it, or use a picture with the paper colour removed, then move and resize it. This is a signature people can see, not a digital certificate.
- **Redaction:** drag a box over a name, a number or a picture, and saving takes it out of the file itself, not only out of sight. No backup is kept, and a page where that cannot be ensured is left as it is.
- **Pages and files:** drag the thumbnails to reorder, turn or delete pages, add the pages of another PDF, and save chosen pages as new files, with full undo and redo.
- **Safe saving:** the original stays untouched until you save, and PinPane asks first when another program changed the file.
- The add-on is a separate, closed-source program and works offline. Text is edited one line at a time and does not flow to the next line.

### Split-Screen Dual-Document View (`Ctrl+\`)
- **Side-by-Side Workspace:** Open any two documents together in the same PinPane window (e.g., PDF + PDF, PDF + Markdown, CSV + JSON, or Image + PDF) from the Titlebar toggle, `Ctrl+\`, or tab right-click (**Open in Split View**).
- **Smooth RTL-Aware Resizing:** Drag the splitter (`25%–75%`), double-click to reset `50/50`, swap panes in one click, or drag & drop files straight into the active pane — with `0 B` extra overhead in single-document mode.

### Quick Wheel (Windows)
Part of the app, with its own page in **Settings → Quick wheel**. Press `Alt` (or any key or side mouse button you choose) while dragging files in Explorer:
- **Preview** the file in the middle of the wheel, and drop it on a format to convert it, offline and next to the original. Nothing is ever replaced.
- **PDF** to Word (with the **PDF editor** add-on), Markdown, text or images; **Markdown and text** to PDF; **spreadsheets** to PDF, CSV, JSON or Markdown; **images** between common formats. Word and PowerPoint files, and `XLSX` to PDF, need the **Office file viewer** add-on.
- **Drop on X** to cancel, or on the **Recycle Bin** to delete the file.
- Off until you turn it on. While waiting in the background it uses about 6 MB of memory.

### File Pictures in Explorer (Windows)
- Markdown, text, JSON, YAML, TOML and CSV files show a picture of their first lines instead of a plain icon, with the type named in a corner: tables in green, data files in purple, text in grey. Arabic files are drawn right to left.
- Another program that already draws a type keeps it. Windows draws the pictures in a process of its own and keeps them on your PC, as it does for photos.
- On in the installed app, off in the portable and `.msi` ones. The switch is in **Settings → Appearance**, and the uninstaller of the installed app removes it all. With the portable or `.msi` app, turn the switch off before you remove it.

### Modular Pack System (`Core vs On-Demand Engine Packs`)
PinPane keeps the Core binary lean by separating heavy format engines into optional, independently managed packs:
- **Lean Core by Default:** PDF, Spreadsheets, Markdown, Structured Text, and Images work immediately with zero heavy Office weight in the Core binary.
- **In-App Packs Manager (`Settings → Packs`):** Browse available packs, toggle built-in lazy packs (`text-editor`), install/update/uninstall optional engine packs in one click, inspect live running PIDs, or stop a running sidecar immediately.
- **Isolated `office-engine` Sidecar (`pinpane-pack-office`):** Downloaded on demand from GitHub Releases with a signed add-on catalog (minisign), strict SHA-256 verification and zip-slip/symlink rejection, launched out-of-process over JSON-RPC with a cache-first fast path, and automatically shut down after **15 seconds of idle** to return memory to the OS.

### Native Bilingual AR/RTL + EN/LTR & Security-First Engineering
- **1-Click Language & Direction Switch:** Full native Arabic (`RTL`) and English (`LTR`) interface (`AR · RTL` ↔ `EN · LTR`), Auto-RTL spreadsheets, and RTL/LTR Markdown controls.
- **Local-First & Zero Telemetry:** No accounts, no tracking, no background uploads. Offline CSP blocks remote Markdown images.
- **Archive & Write Safety:** `SafeArchiveGuard` protects against Zip Bombs, symlinks, and path traversal (`../`). `AtomicFileWriter` writes safely via `.pinpane.tmp` + `sync_all()` + `.bak` backups.
- **Strict Rust Safety Lints:** Workspace-wide `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` and `unsafe_op_in_unsafe_fn`.

## Shortcuts

### Global Overlay Hotkeys
| Shortcut | Action |
| :--- | :--- |
| `Alt + Shift + P` | Show / hide PinPane window from any app |
| `Alt + Shift + T` | Toggle Always-on-Top (`Pinned`) |
| `Alt + Shift + G` | Toggle Ghost Click-Through mode |
| `Alt + Shift + ↑ / ↓` | Adjust opacity (`20%–100%`) even in Ghost Mode |

### Workspace & Viewer Navigation
| Shortcut | Action |
| :--- | :--- |
| `Ctrl + O` / `Ctrl + W` | Open document / close active tab |
| `Ctrl + E` | Toggle Read / Edit mode |
| `Ctrl + S` / `Ctrl + Shift + S` | Save edits / Save As or Export |
| `Ctrl + F` / `Ctrl + H` | Find (with dynamic focus) / Find & Replace in editor |
| `Ctrl + Tab` | Switch between tabs |
| `Ctrl + = / - / 0` | Zoom in, zoom out, or reset zoom |
| `Home / End` | Jump to first or last page |
| `F11` | Toggle fullscreen |
| `Ctrl + Wheel` | Smooth zoom in PDF & Image viewers |
| `Ctrl + Alt + Wheel` | Adjust window opacity directly |
| `Esc` | Dismiss Find, Settings, or exit Fullscreen |

## Architecture

- **Desktop Shell (`src-tauri/`):** Tauri v2 + Rust workspace handling native windowing, global hotkeys, system tray anti-lockout, signed auto-updates, atomic file I/O, and safe IPC.
- **Frontend UI (`src-ui/`):** Svelte 5 with zero-overhead Read Mode and dynamically imported CodeMirror 6 editing bundles loaded only when `Ctrl+E` is invoked.
- **Dedicated PDFium Actor:** Single-threaded non-V8 PDFium worker (zero PDF JavaScript) streaming raw binary page frames over `pinpane://` (`http://pinpane.localhost` on Windows) and `tauri::ipc::Response` inside a 150 MiB byte-bounded LRU cache.
- **Modular Pack System & Isolated Sidecars (`pack-sdk`, `pack-office`):** Heavy Office conversion (`office-engine`) runs in an optional out-of-process `pinpane-pack-office` binary verified via SHA-256 on install, protected by `SafeArchiveGuard`, bypassed automatically on local PDF cache hits, and reaped after 15s of idle.

## Roadmap

*Ticked items are available; the rest are planned:*

- [x] **Modular On-Demand Pack System (`v0.3.0`):** Lean Core viewer decoupled from optional on-demand packs (`office-engine` sidecar + in-app Packs Manager).
- [x] **PDF comments, drawing and page changes** (add-on, Windows).
- [ ] **More PDF editing:** Changing text and images, forms and signatures, merge/split, macOS and Linux.
- [ ] **Image Studio Pack:** Cropping, annotation, resizing, and batch adjustments.
- [ ] **Spreadsheet & Office Edit Packs:** Lightweight in-place editing for tabular and Office documents.
- [x] **Format Converter** (in the Quick Wheel on Windows): Fast local conversions between supported document and image formats.
- [x] **File pictures in Explorer** (Windows): Markdown, text, JSON, YAML, TOML and CSV files show their content. PDF and Office files are planned.
- [ ] **Optional Cloud / Team AI Workspace:** Future separate hosted service — the PinPane desktop application stays pure open source.

## Download

Grab signed installers for Windows (`.exe` NSIS / `.msi` / portable `.zip`), macOS (`.dmg`), and Linux (`.AppImage` / `.deb`) from the [GitHub Releases](https://github.com/Yasir-Alazmi/PinPane/releases/latest) page.

## Building from Source

1. Install **Rust `>= 1.92`**, **Node.js LTS**, **pnpm**, and platform prerequisites (on Windows: Visual Studio C++ Build Tools + WebView2).
2. Stage the non-V8 PDFium binary:
   - Windows: `pwsh ./scripts/fetch-pdfium.ps1`
   - macOS / Linux: `./scripts/fetch-pdfium.sh`
3. Build UI & verify the workspace:
   ```bash
   pnpm --dir src-ui install
   pnpm --dir src-ui build
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
4. Build platform installers:
   ```bash
   pnpm --dir src-ui exec tauri build
   ```

## Contributing

Contributions, bug reports, sample edge-case documents, and translations are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.

To report a security vulnerability privately, see [SECURITY.md](SECURITY.md).

## License & Trademark

PinPane is licensed under the **GNU Affero General Public License v3.0 only (`AGPL-3.0-only`)**.

- [LICENSE](LICENSE) — Full `AGPL-3.0-only` license text.
- [NOTICE](NOTICE) — Third-party attributions and bundled dependency notices.
- [TRADEMARK.md](TRADEMARK.md) — Rules for using the PinPane name, logo, and official branding.
- [SECURITY.md](SECURITY.md) — Responsible disclosure policy.
