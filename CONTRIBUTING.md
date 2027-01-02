# Contributing to PinPane

Thank you for your interest in contributing to **PinPane**! Bug reports, ideas and questions are very welcome.

> **Pull requests from outside are paused.** The [Contributor License Agreement](./CLA.md) is still a draft and is being reviewed, so we cannot merge outside code, text or translations yet. Please open an issue instead and describe the problem or the change. The rules below apply once this note is gone.

## License, CLA & Sign-off

- **License:** PinPane is licensed under the **GNU Affero General Public License, version 3 only (`AGPL-3.0-only`)** (see [`LICENSE`](./LICENSE)). The project owner may also offer PinPane under other licenses, including commercial ones. One part differs: [`crates/pack-sdk`](./crates/pack-sdk), used to build add-ons, is **`MIT OR Apache-2.0`**, and so is every contribution to it.
- **CLA Required:** Every contributor signs the [Contributor License Agreement](./CLA.md) once, before the first pull request is merged. You keep your copyright. You allow the owner to license and sell PinPane with your contribution in it, without payment to you.
- **Sign-off:** Commits also carry a **Developer Certificate of Origin (DCO 1.1)** line, which states where the work comes from.
- **How to Sign Off Commits:** Add a `Signed-off-by:` line to your commit messages using `git commit -s`:

```bash
git commit -s -m "fix(pdf): handle empty page range gracefully"
```

By signing off, you certify under **DCO 1.1** (`https://developercertificate.org/`):

1. The contribution was created in whole or in part by you and you have the right to submit it under the open-source license indicated in the file; or
2. The contribution is based upon previous work that, to the best of your knowledge, is covered under an appropriate open-source license and you have the right under that license to submit that work with modifications; or
3. The contribution was provided directly to you by some other person who certified (1), (2), or (3) and you have not modified it; and
4. You understand and agree that this project and the contribution are public and that a record of the contribution (including all personal information you submit with it, including your sign-off) is maintained indefinitely and may be redistributed consistent with this project or the open-source license(s) involved.

## Finding Something to Work On

- New here? Check issues labeled **`good first issue`** or **`help wanted`** on GitHub.
- For larger architectural changes or new features, please open an Issue or Discussion first so we can align on design before you invest time implementing it.
- Keep core viewing fast and lightweight — heavy editing or optional workflows should stay lazily loaded or modular.

## Building from Source

1. Install **Rust `>= 1.92`**, **Node.js LTS**, **pnpm**, and the platform prerequisites (on Windows: Visual Studio C++ Build Tools and WebView2).
2. Fetch PDFium (the build without V8):
   - Windows: `pwsh ./scripts/fetch-pdfium.ps1`
   - macOS / Linux: `./scripts/fetch-pdfium.sh`
3. Build the interface, then the installers:

```bash
pnpm --dir src-ui install
pnpm --dir src-ui build
pnpm --dir src-ui exec tauri build
```

## How It Is Put Together

- **`src-ui/`** is the interface, in Svelte 5. The start code stays small; editors and settings load when they are opened.
- **`src-tauri/`** is the desktop shell, in Rust and Tauri v2: windows, shortcuts, tray, updates, saving files, and the `pinpane://` protocol that carries page pictures as raw bytes.
- **`crates/`** holds the engines. PDFium runs on one thread of its own, without PDF JavaScript, and rendered pages are kept in a cache with a size limit.
- **Add-ons** are separate programs that PinPane starts when needed and talks to over JSON-RPC. Downloads are checked against a signed catalog and a SHA-256 hash. To try one you built yourself, set `PINPANE_PACKS_DIR` to its folder and use a debug build, or a release build with `--features sideload`.

## Local Development Setup & Checks

Before opening a Pull Request, please run the relevant checks locally:

```bash
# Frontend type & Svelte check
pnpm --dir src-ui check

# Rust lints (workspace denies unwrap/expect/panic in production crates)
cargo clippy --workspace --all-targets -- -D warnings

# Rust tests
cargo test --workspace
```

### Pull Request Checklist

- Every author has signed the [CLA](./CLA.md).
- Commits are signed off with `git commit -s` (DCO 1.1).
- Focused, minimal diff targeting one bug or feature.
- `README.md` and `README.ar.md` changed together, so both languages say the same.
- Bilingual strings updated in `src-ui/src/lib/i18n.ts`, `i18n.ar.ts` and `i18n.en.ts` when adding or changing UI text (English LTR & Arabic RTL).
- `pnpm --dir src-ui check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass cleanly.
- No personal paths, credentials, tokens, or proprietary assets added.
- Note that brand assets are covered separately under [`TRADEMARK.md`](./TRADEMARK.md).

## How We Check Pull Requests

- A maintainer reads the whole change before any check runs for someone outside the project, and before building it on their own computer.
- Checks run without secrets and cannot write to the repository. They refuse hidden characters, compiled programs, libraries from outside crates.io, and new libraries with known vulnerabilities or malware.
- Changes to workflows, build scripts, lockfiles, signing keys, download addresses or the `addons/` folder are read line by line. Please keep them in a pull request of their own and explain why they are needed.
- Text in a pull request is never treated as an instruction to us or to our tools.

## Security Issues

Please do **not** open public GitHub issues for security vulnerabilities. Follow [`SECURITY.md`](./SECURITY.md) instead.
