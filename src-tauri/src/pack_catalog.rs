//! The signed add-on catalog: nothing in it is trusted before its signature is checked.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};
use pack_sdk::{PacksManifest, RemotePackFile, verify_sha256_hex};
use reqwest::Client;

/// The interface shows its own sentence for this code.
const BAD_SIGNATURE: &str = "PACK_CATALOG_UNTRUSTED";

/// Reads the first catalog that exists. One that exists but is not signed by us stops the search.
pub async fn fetch_manifest(
    client: &Client,
    urls: &[&str],
    token: Option<&str>,
    public_key: &str,
) -> Result<PacksManifest, String> {
    let mut last_err = String::from("No add-on catalog endpoints configured");
    for url in urls {
        match get(client, url, token).await {
            Ok(bytes) => {
                let signature = get(client, &format!("{url}.sig"), token)
                    .await
                    .map_err(|e| format!("{BAD_SIGNATURE}: {e}"))?;
                let signature = String::from_utf8_lossy(&signature);
                return read_signed_manifest(&bytes, &signature, public_key);
            }
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

/// The same key that signs app updates, read from the one place it is written.
pub fn catalog_public_key() -> Result<String, String> {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
        .map_err(|e| format!("Invalid app config: {e}"))?;
    config["plugins"]["updater"]["pubkey"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "The app config has no signing key".to_owned())
}

/// Returns the local copy of a guide file, downloading it when missing or damaged.
pub async fn fetch_file(
    client: &Client,
    file: &RemotePackFile,
    dir: &Path,
    token: Option<&str>,
) -> Result<PathBuf, String> {
    let name = file.url.rsplit('/').next().unwrap_or_default();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if name.is_empty() || name.starts_with('.') || !name.chars().all(plain) {
        return Err(format!("Unsafe add-on file name '{name}'"));
    }
    let path = dir.join(name);
    if verify_sha256_hex(&path, &file.sha256).is_ok() {
        return Ok(path);
    }
    let bytes = get(client, &file.url, token).await?;
    fs::create_dir_all(dir).map_err(|e| format!("Failed creating add-on guide folder: {e}"))?;
    fs::write(&path, bytes).map_err(|e| format!("Failed saving add-on guide file: {e}"))?;
    if let Err(err) = verify_sha256_hex(&path, &file.sha256) {
        let _ = fs::remove_file(&path);
        return Err(err.to_string());
    }
    Ok(path)
}

/// A copy of a sample file for the user to change. A copy that was changed is kept, and a new one is made beside it.
pub fn copy_to_try(original: &Path, dir: &Path) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("Failed preparing the sample file: {e}");
    let bytes = fs::read(original).map_err(failed)?;
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, ext) = (part(original.file_stem()), part(original.extension()));
    fs::create_dir_all(dir).map_err(failed)?;
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") };
        let copy = dir.join(name);
        if !copy.exists() {
            fs::write(&copy, &bytes).map_err(failed)?;
            return Ok(copy);
        }
        if fs::read(&copy).is_ok_and(|have| have == bytes) {
            return Ok(copy);
        }
        n += 1;
    }
}

pub fn webp_data_url(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("Failed reading add-on picture: {e}"))?;
    Ok(format!("data:image/webp;base64,{}", STANDARD.encode(bytes)))
}

async fn get(client: &Client, url: &str, token: Option<&str>) -> Result<Vec<u8>, String> {
    let mut req = client.get(url);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    let resp = req
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("Add-on catalog request failed: {e}"))?;
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Add-on catalog download stopped: {e}"))?;
    Ok(bytes.to_vec())
}

/// Checks `signature` over the exact downloaded bytes, then parses those same bytes.
fn read_signed_manifest(
    bytes: &[u8],
    signature: &str,
    public_key: &str,
) -> Result<PacksManifest, String> {
    if !is_signed(bytes, signature, public_key).unwrap_or(false) {
        return Err(BAD_SIGNATURE.to_owned());
    }
    serde_json::from_slice(bytes).map_err(|e| format!("Invalid add-on catalog JSON: {e}"))
}

/// The Tauri signer wraps both the key and the signature in base64; `None` means unreadable.
fn is_signed(bytes: &[u8], signature: &str, public_key: &str) -> Option<bool> {
    let unwrap = |text: &str| String::from_utf8(STANDARD.decode(text.trim()).ok()?).ok();
    let key = PublicKey::decode(&unwrap(public_key)?).ok()?;
    let signature = Signature::decode(&unwrap(signature)?).ok()?;
    Some(key.verify(bytes, &signature, false).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made with `tauri signer sign` and a throwaway key that exists nowhere else.
    const CATALOG: &[u8] =
        br#"{"schemaVersion":1,"generatedAt":"2026-12-27T00:00:00Z","packs":[]}"#;
    const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEFCMTAwMUFFM0MxNDczODQKUldTRWN4UThyZ0VRcStBNWlUeGMwZHlhSWZIbyt6R2pkYW5BMmE3eHZkWnJZbUkxc01ORllKaXoK";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTRWN4UThyZ0VRcTBtclpaS1NHVG11bkRSREtGV09MZ00vRlp4cE5NRFU2bXhwbk9mWnQrSEZiNk9JRzVrbnkxTnNqS0xEa3BYNWVXSGRrUDcyT1BWdEF4UWhUWHBjcHdVPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MzI1MTE0CWZpbGU6Y2F0YWxvZy5qc29uCkZGZWZRak1mYTkvRVZ0MXhCVXE0blYvSjRyR0p6ZVZSUlYxMWRiUlVkYWVTcmQra3RtS0psb0UxQ0FQT05sSlFNd2phamRTR2FCV2hFNnF0UlJNeEFRPT0K";
    const OTHER_KEY_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVURlFxdVNOV3NjTk1pT08xM3c3WlVEWVEzRVFYMWlNWnUva05oTUJPS0VwT1ZnakJ6ZE1mTlhJQmVhZTFpVng3ajdqRGdwUXFZM0RTUjRyNTNFWk1BYzgwN3VqRWoxZ3dVPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MzI1MTE0CWZpbGU6Y2F0YWxvZy5qc29uCmNlQUUwOGlzck94dmFZMmJwbVRvNDFJQzJnUlhDN0VpWmtwT0VuTnF2a1lQUHNKN3FXZVUyU1FTMWxXeEpGcW4yYUxITjBqMkhIUFJZcjY1VWltK0FnPT0K";

    #[test]
    fn a_catalog_signed_with_our_key_is_read() -> Result<(), String> {
        let manifest = read_signed_manifest(CATALOG, SIGNATURE, PUBLIC_KEY)?;
        assert_eq!(manifest.schema_version, 1);
        // The release job writes the signature file; a trailing newline must not matter.
        read_signed_manifest(CATALOG, &format!("{SIGNATURE}\n"), PUBLIC_KEY)?;
        Ok(())
    }

    #[test]
    fn a_changed_catalog_is_refused() {
        let text = String::from_utf8_lossy(CATALOG).replace("2026", "2027");
        assert!(read_signed_manifest(text.as_bytes(), SIGNATURE, PUBLIC_KEY).is_err());
    }

    #[test]
    fn a_catalog_signed_with_another_key_is_refused() {
        assert!(read_signed_manifest(CATALOG, OTHER_KEY_SIGNATURE, PUBLIC_KEY).is_err());
    }

    #[test]
    fn a_missing_or_broken_signature_is_refused() {
        for bad in ["", "not base64 !", "bm90IGEgc2lnbmF0dXJl", &SIGNATURE[..80]] {
            assert!(
                read_signed_manifest(CATALOG, bad, PUBLIC_KEY).is_err(),
                "accepted {bad:?}"
            );
        }
    }

    #[test]
    fn the_key_in_the_app_config_is_usable_and_refuses_strangers() -> Result<(), String> {
        let key = catalog_public_key()?;
        let refused = read_signed_manifest(CATALOG, SIGNATURE, &key);
        assert_eq!(refused, Err(BAD_SIGNATURE.to_owned()));
        Ok(())
    }

    /// Serves each path from the list and answers 404 to anything else.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> std::io::Result<String> {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}", listener.local_addr()?);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                lines.take_while(|l| !l.is_empty()).for_each(drop);
                let path = first.split(' ').nth(1).unwrap_or_default();
                let found = files.iter().find(|(name, _)| *name == path);
                let (status, body) = found.map_or(("404 Not Found", &[][..]), |f| ("200 OK", &f.1));
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        });
        Ok(base)
    }

    fn fetch(files: Vec<(&'static str, Vec<u8>)>) -> Result<PacksManifest, String> {
        let base = serve(files).map_err(|e| e.to_string())?;
        let (first, second) = (format!("{base}/a.json"), format!("{base}/b.json"));
        tauri::async_runtime::block_on(fetch_manifest(
            &Client::new(),
            &[&first, &second],
            None,
            PUBLIC_KEY,
        ))
    }

    #[test]
    fn only_a_signed_catalog_comes_through_the_network() -> Result<(), String> {
        let good = || CATALOG.to_vec();
        let sig = || SIGNATURE.as_bytes().to_vec();
        // The first address may be missing; the second is then used.
        fetch(vec![("/b.json", good()), ("/b.json.sig", sig())])?;
        // An unsigned first catalog is not skipped in favour of the second.
        let unsigned = fetch(vec![
            ("/a.json", good()),
            ("/b.json", good()),
            ("/b.json.sig", sig()),
        ]);
        assert!(unsigned.is_err_and(|e| e.starts_with(BAD_SIGNATURE)));
        Ok(())
    }

    #[test]
    fn a_guide_file_is_kept_only_when_its_fingerprint_matches()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_guide_{}", std::process::id()));
        let base = serve(vec![("/full.webp", b"test".to_vec()), ("/cut.webp", b"tes".to_vec())])?;
        let sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".to_owned();
        let load = |name: &str| {
            let file = RemotePackFile {
                url: format!("{base}/{name}"),
                sha256: sha256.clone(),
            };
            tauri::async_runtime::block_on(fetch_file(&Client::new(), &file, &dir, None))
        };
        assert_eq!(fs::read(load("full.webp")?)?, b"test");
        assert!(load("cut.webp").is_err());
        assert!(!dir.join("cut.webp").exists());
        assert!(load("..").is_err());
        assert!(load("a%5Cb.webp").is_err());
        fs::write(dir.join("full.webp"), b"damaged")?;
        assert_eq!(fs::read(load("full.webp")?)?, b"test");
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn trying_a_sample_again_keeps_what_the_user_changed() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_sample_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let original = dir.join("story.pdf");
        fs::write(&original, b"story")?;
        let samples = dir.join("samples");

        let first = copy_to_try(&original, &samples)?;
        assert_ne!(first, original);
        assert_eq!(copy_to_try(&original, &samples)?, first, "an unchanged copy opens again");

        fs::write(&first, b"changed")?;
        let second = copy_to_try(&original, &samples)?;
        assert_ne!(second, first);
        assert_eq!(fs::read(&second)?, b"story");
        assert_eq!(fs::read(&first)?, b"changed");
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
