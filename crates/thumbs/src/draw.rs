//! The page itself, drawn with what Windows already has: DirectWrite shapes Arabic and finds a font
//! for every letter, Direct2D paints without the graphics card.

use alloc::vec::Vec;
use core::ffi::c_void;
use core::mem::size_of;
use core::ptr::null_mut;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    HBITMAP, HDC, SelectObject,
};
use windows_core::{PCWSTR, Result, w};
use windows_numerics::Vector2;

use crate::page::{Kind, Line, Page, Style, is_rtl};

const PAPER: u32 = 0xFF_FFFF;
const INK: u32 = 0x1F_2933;
const FAINT: u32 = 0xD5_DBE1;
const WASH: u32 = 0xF1_F4F6;
const MARGIN: f32 = 14.0;
/// Width to height of the page, close to A4.
const SHAPE: f32 = 0.77;

/// The colours people know these from: green for tables, as in Excel. Blue, red and orange are kept
/// for Word, PDF and PowerPoint files.
const fn accent(kind: Kind) -> u32 {
    match kind {
        Kind::Markdown | Kind::Text => 0x64_748B,
        Kind::Data => 0x7C_3AED,
        Kind::Table => 0x15_803D,
    }
}

/// Units the page is high. A small picture shows less of the page, in larger letters.
const fn page_units(size: u32) -> f32 {
    match size {
        0..=64 => 130.0,
        65..=128 => 190.0,
        _ => 256.0,
    }
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a }
}

pub fn draw(kind: Kind, name: &str, page: &Page, size: u32) -> Result<HBITMAP> {
    let (w, h) = ((size as f32 * SHAPE) as i32, size as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative: the first row is the top one.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = null_mut();
    // SAFETY: every handle made here is released here, except the bitmap that is returned.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let drawn = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
            let before = SelectObject(dc, bitmap.into());
            let painted = paint(dc, (w, h), kind, name, page);
            SelectObject(dc, before);
            if painted.is_err() {
                let _ = DeleteObject(bitmap.into());
            }
            painted.map(|()| bitmap)
        });
        let _ = DeleteDC(dc);
        drawn
    }
}

struct Canvas {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    right: f32,
    bottom: f32,
    ink: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    faint: ID2D1SolidColorBrush,
    wash: ID2D1SolidColorBrush,
}

fn paint(dc: HDC, (w, h): (i32, i32), kind: Kind, name: &str, page: &Page) -> Result<()> {
    let units = page_units(h as u32);
    // SAFETY: plain COM calls; the arguments outlive them.
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dpi = 96.0 * h as f32 / units;
        let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        })?;
        target.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = |rgb| target.CreateSolidColorBrush(&color(rgb, 1.0), None);
        let canvas = Canvas {
            write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            right: units * w as f32 / h as f32,
            bottom: units,
            ink: brush(INK)?,
            accent: brush(accent(kind))?,
            faint: brush(FAINT)?,
            wash: brush(WASH)?,
            target,
        };
        canvas.target.BeginDraw();
        canvas.target.Clear(Some(&color(PAPER, 1.0)));
        let drawn = match page {
            Page::Lines(lines) => canvas.lines(lines),
            Page::Table(rows) => canvas.table(rows),
        }
        .and_then(|()| canvas.frame(units / h as f32))
        .and_then(|()| canvas.name(name, units / h as f32));
        let ended = canvas.target.EndDraw(None, None);
        drawn.and(ended)
    }
}

impl Canvas {
    fn font(&self, family: PCWSTR, size: f32, bold: bool) -> Result<IDWriteTextFormat> {
        let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        // SAFETY: the names are constants that end in NUL.
        unsafe {
            self.write.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        }
    }

    fn layout(&self, text: &str, font: &IDWriteTextFormat, width: f32, rtl: bool) -> Result<IDWriteTextLayout> {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: `text` outlives the call, which copies it.
        unsafe {
            let layout = self.write.CreateTextLayout(&text, font, width.max(1.0), self.bottom)?;
            if rtl {
                layout.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
            }
            Ok(layout)
        }
    }

    fn put(&self, layout: &IDWriteTextLayout, x: f32, y: f32, brush: &ID2D1SolidColorBrush) {
        let options = D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe { self.target.DrawTextLayout(Vector2 { X: x, Y: y }, layout, brush, options) };
    }

    fn fill(&self, left: f32, top: f32, right: f32, bottom: f32, brush: &ID2D1SolidColorBrush) {
        // SAFETY: called between BeginDraw and EndDraw.
        unsafe { self.target.FillRectangle(&D2D_RECT_F { left, top, right, bottom }, brush) };
    }

    fn lines(&self, lines: &[Line]) -> Result<()> {
        let title = self.font(w!("Segoe UI"), 20.0, true)?;
        let heading = self.font(w!("Segoe UI"), 14.0, true)?;
        let body = self.font(w!("Segoe UI"), 10.5, false)?;
        let code = self.font(w!("Consolas"), 9.5, false)?;
        let only_code = lines.iter().all(|l| l.style == Style::Code);
        let (left, right) = (MARGIN, self.right - MARGIN);
        let mut y = 22.0;
        let mut after_code = false;
        for line in lines {
            if after_code && line.style != Style::Code {
                y += 5.0;
            }
            after_code = line.style == Style::Code;
            if y >= self.bottom {
                break;
            }
            let (font, brush, gap) = match line.style {
                Style::Title => (&title, &self.ink, 6.0),
                Style::Heading => (&heading, &self.accent, 4.0),
                Style::Body => (&body, &self.ink, 4.0),
                Style::Code => (&code, &self.ink, 0.0),
                Style::Rule => {
                    self.fill(left, y + 2.0, right, y + 3.0, &self.faint);
                    y += 8.0;
                    continue;
                }
            };
            let layout = self.layout(&line.text, font, right - left, line.rtl)?;
            let mut size = DWRITE_TEXT_METRICS::default();
            // SAFETY: plain COM calls; the range is clipped to the text by DirectWrite.
            unsafe {
                if line.style == Style::Code {
                    layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                }
                if line.key > 0 {
                    let length = line.text.chars().take(line.key).map(char::len_utf16).sum::<usize>() as u32;
                    layout.SetDrawingEffect(&self.accent, DWRITE_TEXT_RANGE { startPosition: 0, length })?;
                }
                layout.GetMetrics(&mut size)?;
            }
            if line.style == Style::Code && !only_code {
                self.fill(left - 4.0, y, right + 4.0, y + size.height, &self.wash);
            }
            self.put(&layout, left, y, brush);
            y += size.height + gap;
        }
        Ok(())
    }

    fn table(&self, rows: &[Vec<alloc::string::String>]) -> Result<()> {
        const ROW: f32 = 18.0;
        let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        // Few and wide beats many that cannot be read.
        let columns = if self.bottom < 200.0 { columns.min(2) } else { columns };
        let rtl = rows.first().is_some_and(|head| head.iter().any(|cell| is_rtl(cell)));
        let bold = self.font(w!("Segoe UI"), 10.5, true)?;
        let plain = self.font(w!("Segoe UI"), 10.5, false)?;
        let (left, right, top) = (8.0, self.right - 8.0, 18.0);
        let width = (right - left) / columns as f32;
        self.fill(left, top, right, top + ROW, &self.wash);
        let mut y = top;
        for (n, row) in rows.iter().enumerate() {
            if y >= self.bottom {
                break;
            }
            for (c, cell) in row.iter().take(columns).enumerate() {
                let c = if rtl { columns - 1 - c } else { c };
                let (font, brush) = if n == 0 { (&bold, &self.accent) } else { (&plain, &self.ink) };
                let layout = self.layout(cell, font, width - 6.0, rtl)?;
                // SAFETY: plain COM call.
                unsafe { layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)? };
                let x = left + c as f32 * width + 3.0;
                let clip = D2D_RECT_F { left: x, top: y, right: x + width - 6.0, bottom: y + ROW };
                // SAFETY: pushed and popped in pairs, between BeginDraw and EndDraw.
                unsafe {
                    self.target.PushAxisAlignedClip(&clip, Default::default());
                    self.put(&layout, x, y + 1.0, brush);
                    self.target.PopAxisAlignedClip();
                }
            }
            y += ROW;
            self.fill(left, y - 0.5, right, y + 0.5, &self.faint);
        }
        for c in 0..=columns {
            let x = left + c as f32 * width;
            self.fill(x - 0.5, top, x + 0.5, y.min(self.bottom), &self.faint);
        }
        Ok(())
    }

    /// The coloured edge, and the end of the page fading out instead of cutting a line in half.
    fn frame(&self, pixel: f32) -> Result<()> {
        self.fill(0.0, 0.0, self.right, (4.0 * pixel).max(10.0), &self.accent);
        let top = self.bottom - 26.0;
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(PAPER, 0.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: color(PAPER, 1.0) },
        ];
        // SAFETY: called between BeginDraw and EndDraw; `stops` outlives the call.
        unsafe {
            let stops = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let along = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: 0.0, Y: top },
                endPoint: Vector2 { X: 0.0, Y: self.bottom },
            };
            let fade = self.target.CreateLinearGradientBrush(&along, None, &stops)?;
            let area = D2D_RECT_F { left: 0.0, top, right: self.right, bottom: self.bottom };
            self.target.FillRectangle(&area, &fade);
        }
        Ok(())
    }

    /// The type, on the left: on the right Windows puts the icon of the app that opens the file.
    fn name(&self, name: &str, pixel: f32) -> Result<()> {
        // Still readable when the picture is small.
        let height = (14.0 * pixel).max(26.0);
        let text = self.layout(name, &self.font(w!("Segoe UI"), height * 0.62, true)?, self.right, false)?;
        let mut size = DWRITE_TEXT_METRICS::default();
        // SAFETY: plain COM call.
        unsafe { text.GetMetrics(&mut size)? };
        let gap = (3.0 * pixel).max(4.5);
        let (top, pad, corner) = (self.bottom - gap - height, height * 0.275, height * 0.22);
        let rect = D2D_RECT_F { left: gap, top, right: gap + size.width + 2.0 * pad, bottom: top + height };
        // SAFETY: called between BeginDraw and EndDraw.
        let paper = unsafe {
            self.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: corner, radiusY: corner }, &self.accent);
            self.target.CreateSolidColorBrush(&color(PAPER, 1.0), None)?
        };
        self.put(&text, gap + pad, top + (height - size.height) / 2.0, &paper);
        Ok(())
    }
}
