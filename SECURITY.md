# Security Policy

PinPane handles untrusted local documents (PDF, Office archives, spreadsheets, Markdown, JSON, and images), so security is treated as a first-class engineering requirement.

## Reporting a Vulnerability

**Please do not report security vulnerabilities via public GitHub Issues or Discussions.**

Instead, report vulnerabilities privately through **GitHub Security Advisories**:

- **`https://github.com/Yasir-Alazmi/PinPane/security/advisories/new`**

Please include, where possible:

- Affected PinPane version and operating system (Windows / macOS / Linux)
- A clear description of the vulnerability and potential impact
- Minimal reproduction steps or a proof-of-concept file (without real sensitive data)
- Any suggested mitigation or patch (optional)

We will acknowledge reports as quickly as possible and coordinate a fix and public advisory once patched.

## Supported Versions

Security fixes are released for the **latest published release** on GitHub Releases:

| Version | Supported |
| :--- | :---: |
| Latest release (`v0.8.x`) | Yes |
| Older releases | Upgrade to latest |

## PinPane Security Posture (Offline-First)

PinPane is designed to minimize attack surface when opening untrusted files:

- **Non-V8 PDFium Rendering:** PDFium is built without the V8 engine — **PDF JavaScript execution is completely disabled**.
- **Archive & Path Safety (`SafeArchiveGuard`):** Defends OOXML/ZIP-based formats (`.docx`, `.xlsx`, `.pptx`, `.ods`) against zip bombs, excessive decompression ratios, and path traversal attacks.
- **Offline Content Security Policy (CSP):** Blocks unexpected remote network fetches (including remote images in Markdown preview) by default.
- **Strict Rust Safety Lints:** Workspace enforces `unsafe_op_in_unsafe_fn = "deny"` and denies `clippy::unwrap_used`, `clippy::expect_used`, and `clippy::panic` to keep parsers resilient (`catch_unwind` isolation around untrusted third-party parsers).
- **Zero Telemetry:** PinPane does not collect analytics, usage tracking, or document contents.
- **Safe Editing & Atomic Writes:** Working-copy edits never silently overwrite the original file without explicit user confirmation via the Save Decision Dialog.
- **Signed Updates & Add-ons:** App updates and the add-on list are checked against a `Minisign` public key built into the app, and every add-on download is checked by `SHA-256`. PinPane refuses an add-on older than the one installed, or older than the oldest version it accepts. Published builds never run an add-on that was put in place by hand.
