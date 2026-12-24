//! Prints a page this app wrote to PDF, in a browser window nobody sees. The browser is already
//! there for the interface, and it shapes Arabic and splits pages correctly.

use std::path::Path;
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Duration;

use doc_core::{DocError, DocResult};
use tauri::webview::{PageLoadEvent, PlatformWebview};
use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PRINT_ORIENTATION_LANDSCAPE, ICoreWebView2_7, ICoreWebView2Environment6,
};
use webview2_com::PrintToPdfCompletedHandler;
use windows_core::{HSTRING, Interface};

const LABEL: &str = "print";
const ADDRESS: &str = "http://pinpane.localhost/print";
/// A4 in inches.
const PAPER: (f64, f64) = (8.27, 11.69);
const TIMEOUT: Duration = Duration::from_secs(180);

static PAGE: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// The page being printed; `protocol.rs` serves it under [`ADDRESS`].
pub fn current_page() -> Vec<u8> {
    PAGE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Blocks until the PDF is ready, so it must not run on the UI thread.
pub fn html_to_pdf(app: &AppHandle, html: &str, sideways: bool) -> DocResult<Vec<u8>> {
    // One window and one page at a time.
    static BUSY: Mutex<()> = Mutex::new(());
    let _guard = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    let set_page = |page: Vec<u8>| *PAGE.lock().unwrap_or_else(PoisonError::into_inner) = page;
    let out = doc_core::temp_path_unique_for(&std::env::temp_dir().join("pinpane-print"));
    set_page(html.as_bytes().to_vec());
    let printed = print_page(app, &out, sideways)
        .and_then(|()| std::fs::read(&out).map_err(|err| err.to_string()));
    set_page(Vec::new());
    let _ = std::fs::remove_file(&out);
    printed.map_err(|detail| DocError::EngineFailure { detail: format!("printing: {detail}") })
}

fn print_page(app: &AppHandle, out: &Path, sideways: bool) -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    let address = ADDRESS.parse().map_err(|_| "address".to_owned())?;
    let path = HSTRING::from(out.as_os_str());
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(address))
        .visible(false)
        .focused(false)
        .skip_taskbar(true)
        // The page is ours, but its words come from a stranger's file.
        .disable_javascript()
        .on_navigation(|url| url.as_str() == ADDRESS)
        .on_page_load(move |window, load| {
            if load.event() != PageLoadEvent::Finished {
                return;
            }
            let (tx, path) = (tx.clone(), path.clone());
            let done = tx.clone();
            let asked = window.with_webview(move |webview| {
                if let Err(err) = start_printing(&webview, &path, sideways, tx.clone()) {
                    let _ = tx.send(Err(err.to_string()));
                }
            });
            if let Err(err) = asked {
                let _ = done.send(Err(err.to_string()));
            }
        })
        .build()
        .map_err(|err| err.to_string())?;
    let result = rx.recv_timeout(TIMEOUT).unwrap_or_else(|_| Err("no answer".to_owned()));
    let _ = window.destroy();
    result
}

fn start_printing(
    webview: &PlatformWebview,
    path: &HSTRING,
    sideways: bool,
    done: mpsc::Sender<Result<(), String>>,
) -> windows_core::Result<()> {
    let handler = PrintToPdfCompletedHandler::create(Box::new(move |status, printed| {
        let result = match status {
            Ok(()) if printed => Ok(()),
            Ok(()) => Err("refused".to_owned()),
            Err(err) => Err(err.to_string()),
        };
        let _ = done.send(result);
        Ok(())
    }));
    // SAFETY: Tauri runs this on the UI thread that owns these live COM objects, and `path`
    // outlives the call, which copies it.
    unsafe {
        let settings =
            webview.environment().cast::<ICoreWebView2Environment6>()?.CreatePrintSettings()?;
        settings.SetPageWidth(PAPER.0)?;
        settings.SetPageHeight(PAPER.1)?;
        settings.SetShouldPrintBackgrounds(true)?;
        if sideways {
            settings.SetOrientation(COREWEBVIEW2_PRINT_ORIENTATION_LANDSCAPE)?;
        }
        let page = webview.controller().CoreWebView2()?.cast::<ICoreWebView2_7>()?;
        page.PrintToPdf(path, &settings, &handler)
    }
}
