//! Loads the built library the way Windows does and asks it for pictures.
//! `PINPANE_THUMBS_DLL` names the one to load, so a release build can be checked too.
//! `PINPANE_THUMBS_OUT` keeps the pictures, as .bmp files.
#![cfg(windows)]

use std::ffi::c_void;
use std::path::PathBuf;

use windows::Win32::Graphics::Gdi::{BITMAP, BITMAPINFOHEADER, DeleteObject, GetObjectW, HBITMAP};
use windows::Win32::System::Com::IClassFactory;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
use windows::Win32::UI::Shell::{IThumbnailProvider, SHCreateMemStream, WTS_ALPHATYPE};
use windows::core::{Error, GUID, HRESULT, HSTRING, Interface, Result, s};

type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

const CLASS_BASE: u128 = 0x7c1f_3e52_64b8_4d0a_9e37_b1a5_0c2d_4f60;
const MARKDOWN: u128 = 0;
const TEXT: u128 = 1;
const LOG: u128 = 2;
const DATA: u128 = 5;
const TABLE: u128 = 8;

fn library() -> Result<GetClass> {
    let path = match std::env::var_os("PINPANE_THUMBS_DLL") {
        Some(path) => PathBuf::from(path),
        None => {
            let exe = std::env::current_exe().unwrap_or_default();
            let deps = exe.parent().ok_or_else(Error::empty)?;
            [deps.join("pinpane_thumbs.dll"), deps.join("../pinpane_thumbs.dll")]
                .into_iter()
                .find(|p| p.is_file())
                .ok_or_else(Error::empty)?
        }
    };
    unsafe {
        let module = LoadLibraryW(&HSTRING::from(path.to_string_lossy().as_ref()))?;
        let entry = GetProcAddress(module, s!("DllGetClassObject")).ok_or_else(Error::from_thread)?;
        Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, GetClass>(entry))
    }
}

/// Width, height and the pixels from the top.
fn picture(kind: u128, data: &[u8], size: u32) -> Result<(i32, i32, Vec<u32>)> {
    unsafe {
        let mut factory: Option<IClassFactory> = None;
        let class = GUID::from_u128(CLASS_BASE + kind);
        library()?(&class, &IClassFactory::IID, (&raw mut factory).cast()).ok()?;
        let thumb: IThumbnailProvider = factory.ok_or_else(Error::empty)?.CreateInstance(None)?;
        let stream = SHCreateMemStream(Some(data)).ok_or_else(Error::empty)?;
        thumb.cast::<IInitializeWithStream>()?.Initialize(&stream, 0)?;
        let (mut bitmap, mut alpha) = (HBITMAP::default(), WTS_ALPHATYPE::default());
        thumb.GetThumbnail(size, &mut bitmap, &mut alpha)?;
        let mut info = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast()));
        let count = usize::try_from(info.bmWidth * info.bmHeight).unwrap_or(0);
        let pixels = std::slice::from_raw_parts(info.bmBits.cast::<u32>(), count).to_vec();
        let _ = DeleteObject(bitmap.into());
        Ok((info.bmWidth, info.bmHeight, pixels))
    }
}

fn keep(name: &str, (w, h, pixels): &(i32, i32, Vec<u32>)) {
    let Some(dir) = std::env::var_os("PINPANE_THUMBS_OUT") else { return };
    let mut file = b"BM".to_vec();
    file.extend((54 + pixels.len() as u32 * 4).to_le_bytes());
    file.extend([0, 0, 0, 0, 54, 0, 0, 0]);
    file.extend((size_of::<BITMAPINFOHEADER>() as u32).to_le_bytes());
    file.extend(w.to_le_bytes());
    file.extend((-h).to_le_bytes());
    file.extend([1, 0, 32, 0]);
    file.extend([0; 24]);
    pixels.iter().for_each(|p| file.extend(p.to_le_bytes()));
    assert!(std::fs::write(PathBuf::from(dir).join(format!("{name}.bmp")), file).is_ok());
}

const SAMPLES: [(&str, u128, &str); 5] = [
    ("markdown", MARKDOWN, "# خطة الحديقة\n\nنزرع في **الربيع** ونسقي في الصباح.\n\n## الأدوات\n\n- مجرفة صغيرة\n- رشاش ماء\n- [x] قفازات\n\n## ملاحظات\n\nالتربة تحتاج سمادًا قبل الزراعة بأسبوع، ثم نغطيها حتى لا تجف.\n\n```\nwater --every 2d\n```\n\nنراجع الخطة كل شهر ونكتب ما تغير فيها."),
    ("text", TEXT, "Shopping list\n\nTomatoes\nOnions\nOlive oil\nBread\n\nCall the plumber on Monday, he said that the kitchen tap needs a new part.\n\nملاحظة: لا تنسَ القهوة."),
    ("data", DATA, r#"{"name":"garden","version":2,"plants":[{"kind":"tomato","rows":3},{"kind":"onion","rows":1}],"water":{"every":"2 days","at":"06:30"}}"#),
    ("table", TABLE, "الاسم,المدينة,المبلغ\nأحمد,حائل,120\nسارة,الرياض,85\nخالد,جدة,240\nنورة,الدمام,60\nفهد,أبها,310\nريم,تبوك,95\nسعد,الباحة,44\nمها,نجران,72\n"),
    ("table-en", TABLE, "Item;Qty;Price;Total\nPump;2;40;80\nHose;5;12;60\nSoil;10;3;30\n"),
];

#[test]
fn every_kind_becomes_a_page_with_ink_on_it() -> Result<()> {
    for (name, kind, source) in SAMPLES {
        for size in [32, 48, 96, 256, 1024] {
            let made = picture(kind, source.as_bytes(), size)?;
            keep(&format!("{name}-{size}"), &made);
            let (w, h, pixels) = made;
            assert_eq!((w, h), ((size as f32 * 0.77) as i32, size as i32), "{name}");
            let below_the_edge = pixels.iter().skip(pixels.len() / 10);
            let inked = below_the_edge.filter(|p| p.to_le_bytes().iter().take(3).any(|c| *c < 200)).count();
            assert!(inked * 500 > pixels.len(), "{name} at {size}: {inked} inked of {}", pixels.len());
        }
    }
    Ok(())
}

#[test]
fn files_that_are_not_text_are_refused() {
    assert!(picture(TEXT, b"", 256).is_err());
    assert!(picture(MARKDOWN, b"PK\x03\x04\0\0\0", 256).is_err());
    assert!(picture(TABLE, b"\n\n", 256).is_err());
    assert!(picture(10, b"text", 256).is_err());
}

/// Windows never tells the library what the file is called, so each type has a class of its own.
#[test]
fn each_type_carries_its_own_name() -> Result<()> {
    for size in [48, 256] {
        assert!(picture(TEXT, b"one", size)? != picture(LOG, b"one", size)?, "{size}");
    }
    Ok(())
}
