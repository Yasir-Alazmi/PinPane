# Contributing to PinPane

Thank you for your interest in contributing to **PinPane**! Bug reports, documentation improvements, translations (English & Arabic RTL), and Pull Requests are very welcome.

## License, CLA & Sign-off

- **License:** PinPane is licensed under the **GNU Affero General Public License, version 3 only (`AGPL-3.0-only`)** (see [`LICENSE`](./LICENSE)). The project owner may also offer PinPane under other licenses, including commercial ones.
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
- Bilingual strings updated in `src-ui/src/lib/i18n.ts`, `i18n.ar.ts` and `i18n.en.ts` when adding or changing UI text (English LTR & Arabic RTL).
- `pnpm --dir src-ui check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass cleanly.
- No personal paths, credentials, tokens, or proprietary assets added.
- Note that brand assets are covered separately under [`TRADEMARK.md`](./TRADEMARK.md).

## Security Issues

Please do **not** open public GitHub issues for security vulnerabilities. Follow [`SECURITY.md`](./SECURITY.md) instead.
