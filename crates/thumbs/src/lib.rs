//! Draws the first page of text files for Windows Explorer, so they show what is in them instead of
//! PinPane's icon. Windows loads this library in a process of its own, away from Explorer, hands it
//! the file as a stream and keeps the picture. Nothing here opens a path or the network.
#![cfg(windows)]
#![allow(non_snake_case)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[cfg(not(test))]
mod bare;
mod draw;
mod page;

use alloc::{string::String, vec, vec::Vec};
use core::cell::RefCell;
use core::ffi::c_void;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicIsize, Ordering};

use page::{Kind, page};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, E_UNEXPECTED, ERROR_ALREADY_INITIALIZED,
    S_FALSE, S_OK,
};
use windows::Win32::Globalization::{CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl};
use windows::Win32::UI::Shell::{IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_RGB};
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

/// The last digit names the type of file: Windows gives a stream, never the name.
/// `src-tauri/src/thumbnails.rs` registers the same ones.
const CLASS_BASE: u128 = 0x7c1f_3e52_64b8_4d0a_9e37_b1a5_0c2d_4f60;
const TYPES: [(Kind, &str); 10] = [
    (Kind::Markdown, "MD"),
    (Kind::Text, "TXT"),
    (Kind::Text, "LOG"),
    (Kind::Data, "INI"),
    (Kind::Data, "CONF"),
    (Kind::Data, "JSON"),
    (Kind::Data, "YAML"),
    (Kind::Data, "TOML"),
    (Kind::Table, "CSV"),
    (Kind::Table, "TSV"),
];

/// The first page never needs more, and a folder of large logs stays quick.
const READ_MAX: usize = 64 * 1024;

/// Objects and locks alive; Windows may unload the library at zero.
static LIVE: AtomicIsize = AtomicIsize::new(0);

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Provider {
    kind: Kind,
    name: &'static str,
    source: RefCell<Option<String>>,
}

impl Provider {
    fn new((kind, name): (Kind, &'static str)) -> Self {
        LIVE.fetch_add(1, Ordering::Relaxed);
        Self { kind, name, source: RefCell::new(None) }
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Ref<'_, IStream>, _mode: u32) -> Result<()> {
        let stream = stream.ok()?;
        let mut source = self.source.try_borrow_mut().map_err(|_| E_FAIL)?;
        if source.is_some() {
            return Err(ERROR_ALREADY_INITIALIZED.into());
        }
        let mut data = vec![0u8; READ_MAX];
        let mut len = 0;
        while let Some(rest) = data.get_mut(len..).filter(|rest| !rest.is_empty()) {
            let mut got = 0u32;
            // SAFETY: `rest` is writable for the length given, which is at most READ_MAX.
            unsafe { stream.Read(rest.as_mut_ptr().cast(), rest.len() as u32, Some(&mut got)) }.ok()?;
            if got == 0 {
                break;
            }
            len += got as usize;
        }
        data.truncate(len);
        *source = Some(decode(&data).ok_or(E_FAIL)?);
        Ok(())
    }
}

/// `None` for what is not text, whatever its name says.
fn decode(data: &[u8]) -> Option<String> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks().0.iter().copied().map(unit).collect();
        String::from_utf16_lossy(&units)
    };
    match data {
        [0xFF, 0xFE, rest @ ..] => return Some(wide(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => return Some(wide(rest, u16::from_be_bytes)),
        _ if data.contains(&0) => return None,
        _ => {}
    }
    match core::str::from_utf8(data) {
        Ok(text) => Some(text.into()),
        // Reading stopped in the middle of a letter.
        Err(err) if err.error_len().is_none() => {
            data.get(..err.valid_up_to()).map(|whole| String::from_utf8_lossy(whole).into_owned())
        }
        // An older file, in the language Windows is set to.
        Err(_) => {
            let mut out = vec![0u16; data.len()];
            // SAFETY: both buffers are valid for the lengths the slices carry.
            let len = unsafe { MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), data, Some(&mut out)) };
            out.truncate(usize::try_from(len).unwrap_or(0));
            Some(String::from_utf16_lossy(&out))
        }
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, size: u32, bitmap: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let source = self.source.try_borrow().map_err(|_| E_FAIL)?;
        let page = page(self.kind, source.as_deref().ok_or(E_UNEXPECTED)?).ok_or(E_FAIL)?;
        let drawn = draw::draw(self.kind, self.name, &page, size.clamp(16, 1024))?;
        // SAFETY: checked above; Windows owns both and now the bitmap too.
        unsafe {
            *bitmap = drawn;
            *alpha = WTSAT_RGB;
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory((Kind, &'static str));

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<'_, IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: `out` was checked; COM asks for null on failure.
        unsafe { *out = null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: IThumbnailProvider = Provider::new(self.0).into();
        // SAFETY: both pointers were checked above.
        unsafe { provider.query(iid, out).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        LIVE.fetch_add(if lock.as_bool() { 1 } else { -1 }, Ordering::Relaxed);
        Ok(())
    }
}

/// # Safety
/// Called by COM, with pointers it owns.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked above.
    let class = unsafe {
        *out = null_mut();
        (*class).to_u128()
    };
    let wanted = class.checked_sub(CLASS_BASE).and_then(|n| usize::try_from(n).ok()).and_then(|n| TYPES.get(n));
    let Some(wanted) = wanted else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let factory: IClassFactory = Factory(*wanted).into();
    // SAFETY: checked above.
    unsafe { factory.query(iid, out) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE.load(Ordering::Relaxed) == 0 { S_OK } else { S_FALSE }
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn text_is_read_in_the_encodings_files_have() {
        let is = |data: &[u8], text: &str| assert_eq!(decode(data).as_deref(), Some(text));
        is("نص".as_bytes(), "نص");
        is(b"\xD9\x86\xD8", "ن"); // cut in the middle of a letter
        is(&[0xFF, 0xFE, 0x46, 0x06], "ن");
        is(&[0xFE, 0xFF, 0x06, 0x46], "ن");
        // Arabic or not depends on the machine; that it is read at all does not.
        assert_eq!(decode(&[0xE4, 0xD5]).map(|t| t.chars().count()), Some(2));
        assert_eq!(decode(b"PK\x03\x04\0\0"), None);
    }
}
