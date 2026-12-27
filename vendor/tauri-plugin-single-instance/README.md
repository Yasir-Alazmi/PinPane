# tauri-plugin-single-instance, with zbus 6

A copy of [`tauri-plugin-single-instance`](https://crates.io/crates/tauri-plugin-single-instance) 2.5.5
by the Tauri Programme within The Commons Conservancy, MIT OR Apache-2.0.

The published 2.x plugin needs zbus 5, which has
[RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724) and no fixed release. Changed here:

- `src/platform_impl/linux.rs` and `tests/dbus_errors.rs` use zbus 6;
- `tests/instance_lock.rs` is left out of Windows builds;
- `Cargo.toml` is reduced to what PinPane builds, without the `deep-link` feature.

Remove this folder and its `[patch.crates-io]` entry once a 2.x release of the plugin uses zbus 6.9 or newer.
