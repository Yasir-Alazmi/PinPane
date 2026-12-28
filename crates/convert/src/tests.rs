use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use doc_core::{DocError, DocResult};
use engine_pdf::{PdfActorHandle, PdfiumLocator};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Fixture {
    dir: PathBuf,
    pdf: PdfActorHandle,
}

impl Fixture {
    fn new(name: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_convert_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        // PDFium loads once per process, so every test shares one actor.
        static PDF: Mutex<Option<PdfActorHandle>> = Mutex::new(None);
        let mut shared = PDF.lock().map_err(|_| "PDF actor lock")?;
        let pdf = match shared.as_ref() {
            Some(pdf) => pdf.clone(),
            None => {
                let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources");
                let locator = PdfiumLocator { resource_dir: Some(resources) };
                shared.insert(PdfActorHandle::spawn(locator)?).clone()
            }
        };
        Ok(Self { dir, pdf })
    }

    fn convert(&self, src: &Path, target: Target) -> DocResult<PathBuf> {
        self.convert_until(src, target, |_, _| true)
    }

    fn convert_until(
        &self,
        src: &Path,
        target: Target,
        mut keep_going: impl FnMut(usize, usize) -> bool,
    ) -> DocResult<PathBuf> {
        // Stand in for the add-ons: Office "converts" by returning the PDF lying next to the source.
        let engines = Engines {
            pdf: &self.pdf,
            office_pdf: &|path| Ok(path.with_extension("pdf")),
            office_text: &|_| Ok("نص مستند".to_owned()),
            pdf_word: &|path, out| {
                if path.ends_with("scan.pdf") {
                    return Err(engine_error(NO_TEXT));
                }
                Ok(fs::write(out, "a Word file")?)
            },
            // Stands in for the browser: the "PDF" is the page itself, so tests can read it.
            html_pdf: &|html, (w, h)| Ok(format!("{html}<!--paper {w}x{h}-->").into_bytes()),
        };
        convert(src, target, &self.dir, &engines, &mut keep_going)
    }

    fn names(&self) -> Result<Vec<String>, std::io::Error> {
        let mut names = fs::read_dir(&self.dir)?
            .map(|entry| entry.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        names.sort();
        Ok(names)
    }

    fn pdf_pages(&self, path: &Path) -> DocResult<usize> {
        let meta = self.pdf.open_document(path.to_string_lossy().into_owned(), path.to_path_buf())?;
        self.pdf.close_document(meta.id);
        Ok(meta.page_count)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn text_pdf(path: &Path, pages: &[&str]) -> TestResult {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let mut kids: Vec<Object> = Vec::new();
    for text in pages {
        let content = format!("BT /F1 24 Tf 40 700 Td ({text}) Tj ET");
        let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        kids.push(
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages_id, "Contents" => content,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            })
            .into(),
        );
    }
    let count = i64::try_from(kids.len())?;
    doc.objects.insert(
        pages_id,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.save(path)?;
    Ok(())
}

#[test]
fn offers_only_formats_that_make_sense() {
    use Target::*;
    let of = |name: &str| targets_for(Path::new(name));
    assert_eq!(of("a.pdf"), [Png, Jpg, Webp, Tiff, Docx, Markdown, Txt]);
    assert_eq!(of("a.DOCX"), [Pdf, Png, Jpg, Txt]);
    assert_eq!(of("a.pptx"), [Pdf, Png, Jpg, Txt]);
    assert_eq!(of("a.doc"), [Txt]);
    assert_eq!(of("a.xlsx"), [Pdf, Csv, Tsv, Json, Html, Markdown]);
    assert_eq!(of("a.xls"), [Xlsx, Pdf, Csv, Tsv, Json, Html, Markdown]);
    assert_eq!(of("a.csv"), [Xlsx, Pdf, Tsv, Json, Html, Markdown]);
    assert_eq!(of("a.tsv"), [Xlsx, Pdf, Csv, Json, Html, Markdown]);
    assert_eq!(of("a.png"), [Jpg, Webp, Pdf, Tiff, Bmp, Gif, Ico]);
    assert_eq!(of("a.tga").len(), 8);
    assert_eq!(of("a.svg"), [Png, Jpg, Webp, Pdf, Tiff, Ico]);
    assert_eq!(of("a.yml"), [Json, Toml, Csv, Xlsx]);
    assert_eq!(of("a.md"), [Pdf, Html]);
    assert_eq!(of("a.log"), [Pdf, Html]);
    assert!(of("a.zip").is_empty());
}

#[test]
fn a_file_never_becomes_its_own_format_under_another_extension() {
    use Target::*;
    let pairs = [
        ("jpeg", Jpg), ("jfif", Jpg), ("tif", Tiff), ("yml", Yaml), ("m4v", Mp4), ("ico", Ico),
    ];
    for (ext, own) in pairs {
        let offered = targets_for(&PathBuf::from(format!("a.{ext}")));
        assert!(!offered.contains(&own), "{ext}: {offered:?}");
    }
}

/// More than eight slices are too thin for their labels.
#[test]
fn every_known_type_fits_on_one_wheel() {
    for (ext, _) in EXTENSIONS {
        let offered = targets_for(&PathBuf::from(format!("a.{ext}")));
        assert!(offered.len() <= 8, "{ext}: {offered:?}");
        assert!(!offered.is_empty() || !cfg!(windows), "{ext}");
    }
}

#[test]
fn several_files_offer_only_shared_formats() {
    let paths = ["a.pdf", "b.png"].map(PathBuf::from);
    assert_eq!(common_targets(&paths, true), [Target::Jpg, Target::Webp, Target::Tiff]);
    assert_eq!(common_targets(&paths, false), [Target::Jpg, Target::Webp]);
    assert!(common_targets(&[], true).is_empty());
}

#[test]
fn only_word_powerpoint_and_excel_layout_need_the_office_pack() {
    let needs = |name: &str, target| needs_addon(Path::new(name), target) == Some(Addon::Office);
    assert!(needs("a.docx", Target::Txt) && needs("a.ppt", Target::Txt));
    assert!(needs("a.xlsx", Target::Pdf) && !needs("a.xlsx", Target::Json));
    // Old workbooks are laid out by our own page, because the pack cannot read them.
    assert!(!needs("a.xls", Target::Pdf) && !needs("a.csv", Target::Pdf));
}

#[test]
fn a_pdf_needs_the_pdf_addon_only_to_become_a_word_file() {
    let needs = |target| needs_addon(Path::new("a.pdf"), target);
    assert_eq!(needs(Target::Docx), Some(Addon::Pdf));
    assert_eq!(needs(Target::Txt), None);
}

#[test]
fn a_pdf_becomes_a_word_file_and_a_failure_leaves_no_empty_one() -> TestResult {
    let fx = Fixture::new("word")?;
    let src = fx.dir.join("report.pdf");
    text_pdf(&src, &["Hello"])?;
    let out = fx.convert(&src, Target::Docx)?;
    assert_eq!(out, fx.dir.join("report.docx"));
    assert_eq!(fs::read_to_string(&out)?, "a Word file");

    let scan = fx.dir.join("scan.pdf");
    text_pdf(&scan, &[""])?;
    assert!(fx.convert(&scan, Target::Docx).is_err_and(|e| e.to_string().contains(NO_TEXT)));
    assert!(!fx.dir.join("scan.docx").exists());
    Ok(())
}

#[test]
fn single_page_pdf_becomes_one_image() -> TestResult {
    let fx = Fixture::new("pdf1")?;
    let src = fx.dir.join("تقرير.pdf");
    text_pdf(&src, &["Hello"])?;
    let png = fx.convert(&src, Target::Png)?;
    assert_eq!(png, fx.dir.join("تقرير.png"));
    // A4 at 200 DPI.
    assert_eq!(image::open(&png)?.width(), 1653);
    assert!(fs::metadata(&png)?.len() < 200_000, "a nearly empty page: {}", fs::metadata(&png)?.len());
    let jpg = fx.convert(&src, Target::Jpg)?;
    assert_eq!(image::guess_format(&fs::read(jpg)?)?, ImageFormat::Jpeg);
    Ok(())
}

#[test]
fn multi_page_pdf_becomes_a_folder_of_ordered_images() -> TestResult {
    let fx = Fixture::new("pdfn")?;
    let src = fx.dir.join("book.pdf");
    text_pdf(&src, &["p"; 11])?;
    let mut seen = Vec::new();
    let out = fx.convert_until(&src, Target::Png, |done, total| {
        seen.push((done, total));
        true
    })?;
    assert_eq!(out, fx.dir.join("book"));
    assert_eq!(fs::read_dir(&out)?.count(), 11);
    assert!(out.join("book-01.png").is_file() && out.join("book-11.png").is_file());
    assert_eq!(seen.first(), Some(&(0, 11)));
    assert_eq!(seen.last(), Some(&(11, 11)));
    Ok(())
}

#[test]
fn cancelling_leaves_no_file_and_no_folder() -> TestResult {
    let fx = Fixture::new("cancel")?;
    let src = fx.dir.join("book.pdf");
    text_pdf(&src, &["p"; 4])?;
    let res = fx.convert_until(&src, Target::Png, |done, _| done < 2);
    assert!(matches!(res, Err(DocError::RenderCancelled)));
    assert_eq!(fx.names()?, ["book.pdf"]);
    Ok(())
}

#[test]
fn existing_files_are_never_replaced() -> TestResult {
    let fx = Fixture::new("clash")?;
    let src = fx.dir.join("data.csv");
    fs::write(&src, "a,b\n1,2\n")?;
    fs::write(fx.dir.join("data.md"), "mine")?;
    assert_eq!(fx.convert(&src, Target::Markdown)?, fx.dir.join("data (2).md"));
    assert_eq!(fx.convert(&src, Target::Markdown)?, fx.dir.join("data (3).md"));
    assert_eq!(fs::read_to_string(fx.dir.join("data.md"))?, "mine");
    assert_eq!(fs::read_to_string(&src)?, "a,b\n1,2\n");
    Ok(())
}

#[test]
fn pdf_text_is_extracted_and_a_scan_says_so() -> TestResult {
    let fx = Fixture::new("text")?;
    let src = fx.dir.join("t.pdf");
    text_pdf(&src, &["First", "Second"])?;
    let text = fs::read_to_string(fx.convert(&src, Target::Txt)?)?;
    assert!(text.contains("First") && text.contains("Second"));

    let scan = fx.dir.join("scan.pdf");
    text_pdf(&scan, &[""])?;
    let err = fx.convert(&scan, Target::Txt).map_err(|e| e.to_string());
    assert!(err.is_err_and(|e| e.contains(NO_TEXT)));
    assert!(!fx.dir.join("scan.txt").exists());
    Ok(())
}

#[test]
fn pdf_becomes_markdown_that_prints_on_the_same_page() -> TestResult {
    let fx = Fixture::new("pdf_md")?;
    let src = fx.dir.join("t.pdf");
    text_pdf(&src, &["Hello strange world", "Second page"])?;
    let made = fx.convert(&src, Target::Markdown)?;
    let text = fs::read_to_string(&made)?;
    assert!(text.contains("pinpane-layout: page 595x842; margins 118 "), "{text}");
    assert!(text.contains("\nHello strange world\n") && text.contains("text 24.0 "), "{text}");
    let page = fs::read_to_string(fx.convert(&made, Target::Pdf)?)?;
    assert!(page.contains("@page{size:595pt 842pt}") && page.contains("'Arial'"), "{page}");
    assert!(page.contains("<!--paper 595x842-->") && !page.contains("pinpane-layout"), "{page}");

    let scan = fx.dir.join("scan.pdf");
    text_pdf(&scan, &[""])?;
    let err = fx.convert(&scan, Target::Markdown).map_err(|e| e.to_string());
    assert!(err.is_err_and(|e| e.contains(NO_TEXT)));
    Ok(())
}

#[test]
fn a_strangers_layout_note_cannot_add_style() {
    let note = "---\npinpane-layout: page 9x9; margins a b; text 11 1.4 x'}*{color:red; h1 20 center </style>\n---\nhi";
    let page = page::from_markdown("t", note, Path::new("."));
    assert!(!page.contains("*{color:red") && !page.contains("size:9pt"), "{page}");
    assert_eq!(page.matches("</style>").count(), 1);
}

#[test]
fn transparent_png_gets_a_white_jpg_background() -> TestResult {
    let fx = Fixture::new("alpha")?;
    let src = fx.dir.join("logo.png");
    RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0])).save(&src)?;
    let out = image::open(fx.convert(&src, Target::Jpg)?)?.to_rgb8();
    assert!(out.get_pixel(4, 4).0.iter().all(|c| *c > 250));
    let webp = image::open(fx.convert(&src, Target::Webp)?)?.to_rgba8();
    assert_eq!(webp.get_pixel(4, 4).0[3], 0);
    Ok(())
}

#[test]
fn images_become_readable_pdfs() -> TestResult {
    let fx = Fixture::new("imgpdf")?;
    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(60, 30, Rgb([200, 30, 30])));
    for name in ["a.png", "b.jpg", "c.bmp", "d.gif"] {
        let src = fx.dir.join(name);
        img.save(&src)?;
        let pdf = fx.convert(&src, Target::Pdf)?;
        assert_eq!(fx.pdf_pages(&pdf)?, 1, "{name}");
        let shot = image::open(fx.convert(&pdf, Target::Png)?)?.to_rgb8();
        let px = shot.get_pixel(shot.width() / 2, shot.height() / 2).0;
        assert!(px[0] > 180 && px[1] < 60, "{name}: {px:?}");
    }
    Ok(())
}

#[test]
fn phone_photos_come_out_upright() -> TestResult {
    let fx = Fixture::new("exif")?;
    let src = fx.dir.join("photo.jpg");
    DynamicImage::ImageRgb8(RgbImage::new(40, 20)).save(&src)?;
    // EXIF block saying "rotate 90 degrees", placed right after the JPEG start marker.
    let exif = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let mut bytes = fs::read(&src)?;
    bytes.splice(2..2, exif.iter().copied());
    fs::write(&src, bytes)?;
    let png = image::open(fx.convert(&src, Target::Png)?)?;
    assert_eq!((png.width(), png.height()), (20, 40));
    let pdf = fx.convert(&src, Target::Pdf)?;
    let shot = image::open(fx.convert(&pdf, Target::Png)?)?;
    assert!(shot.height() > shot.width());
    Ok(())
}

#[test]
fn workbook_with_several_sheets_becomes_one_csv_each() -> TestResult {
    let fx = Fixture::new("sheets")?;
    let src = fx.dir.join("one.csv");
    fs::write(&src, "الاسم,الرمز\nأحمد,007\n")?;
    let xlsx = fx.convert(&src, Target::Xlsx)?;
    let csv = fx.convert(&xlsx, Target::Csv)?;
    assert_eq!(csv, fx.dir.join("one (2).csv"));
    assert_eq!(fs::read_to_string(csv)?, "\u{feff}الاسم,الرمز\r\nأحمد,007\r\n");

    let rows = [vec!["x".to_owned()]];
    let named = [("a/b".to_owned(), rows.to_vec()), ("a?b".to_owned(), rows.to_vec())];
    let out = write_csv_folder(&fx.dir, "wb", Target::Csv, &named, &mut |_, _| true)?;
    assert!(out.join("a_b.csv").is_file() && out.join("a_b (2).csv").is_file());
    Ok(())
}

#[test]
fn office_files_go_through_the_office_engine() -> TestResult {
    let fx = Fixture::new("office")?;
    let src = fx.dir.join("memo.docx");
    fs::write(&src, "stub")?;
    text_pdf(&fx.dir.join("memo.pdf"), &["Memo"])?;
    assert_eq!(fx.convert(&src, Target::Pdf)?, fx.dir.join("memo (2).pdf"));
    assert_eq!(fx.convert(&src, Target::Png)?, fx.dir.join("memo.png"));
    assert_eq!(fs::read_to_string(fx.convert(&src, Target::Txt)?)?, "نص مستند");
    Ok(())
}

#[test]
fn thumbnails_are_small_and_leave_the_file_free() -> TestResult {
    let fx = Fixture::new("thumb")?;
    let pdf = fx.dir.join("a.pdf");
    text_pdf(&pdf, &["x"])?;
    assert_eq!(image::load_from_memory(&thumbnail(&fx.pdf, &pdf, 240)?)?.width(), 240);
    let png = fx.dir.join("b.png");
    RgbImage::new(900, 300).save(&png)?;
    let small = image::load_from_memory(&thumbnail(&fx.pdf, &png, 240)?)?;
    assert_eq!((small.width(), small.height()), (240, 80));
    fs::remove_file(&pdf)?;
    Ok(())
}

#[test]
fn refuses_a_format_that_was_not_offered() -> TestResult {
    let fx = Fixture::new("refuse")?;
    let src = fx.dir.join("a.md");
    fs::write(&src, "# hi")?;
    assert!(matches!(fx.convert(&src, Target::Mp3), Err(DocError::UnsupportedFormat { .. })));
    Ok(())
}

/// Every picture type this crate reads, into every format offered for it.
#[test]
fn every_picture_type_converts_to_every_offered_format() -> TestResult {
    let fx = Fixture::new("matrix")?;
    let rgb = RgbImage::from_pixel(300, 150, Rgb([200, 30, 30]));
    let img = DynamicImage::ImageRgb8(rgb);
    for ext in ["png", "jpg", "webp", "gif", "bmp", "tif", "tga", "qoi", "ppm", "ico", "exr", "hdr", "ff"] {
        let src = fx.dir.join(format!("{ext}.{ext}"));
        match ext {
            "ico" => img.thumbnail_exact(64, 32).to_rgba8().save(&src)?,
            "exr" | "hdr" => DynamicImage::ImageRgb32F(img.to_rgb32f()).save(&src)?,
            "ff" => DynamicImage::ImageRgba16(img.to_rgba16()).save(&src)?,
            _ => img.save(&src)?,
        }
        for target in targets_for(&src) {
            let out = fx.convert(&src, target).map_err(|e| format!("{ext} -> {target:?}: {e}"))?;
            if target == Target::Pdf {
                assert_eq!(fx.pdf_pages(&out)?, 1, "{ext}");
                continue;
            }
            let back = image::open(&out).map_err(|e| format!("{ext} -> {target:?}: {e}"))?.to_rgb8();
            let [r, g, _] = back.get_pixel(back.width() / 2, back.height() / 2).0;
            assert!(r > 150 && g < 110, "{ext} -> {target:?}: {r} {g}");
        }
    }
    Ok(())
}

#[test]
fn icons_are_square_and_small() -> TestResult {
    let fx = Fixture::new("ico")?;
    let src = fx.dir.join("wide.png");
    RgbaImage::from_pixel(1000, 400, Rgba([9, 9, 200, 255])).save(&src)?;
    let icon = image::open(fx.convert(&src, Target::Ico)?)?.to_rgba8();
    assert_eq!((icon.width(), icon.height()), (256, 256));
    assert_eq!(icon.get_pixel(128, 2).0[3], 0, "padding is clear");
    assert_eq!(icon.get_pixel(128, 128).0[3], 255);
    Ok(())
}

#[test]
fn svg_is_drawn_large_and_never_reads_other_files() -> TestResult {
    let fx = Fixture::new("svg")?;
    let secret = fx.dir.join("secret.png");
    RgbImage::from_pixel(10, 10, Rgb([255, 0, 0])).save(&secret)?;
    let src = fx.dir.join("شعار.svg");
    let link = secret.to_string_lossy().replace('\\', "/");
    fs::write(
        &src,
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="10">
            <rect width="10" height="10" fill="#00f"/>
            <image x="10" width="10" height="10" xlink:href="{link}"/></svg>"##
        ),
    )?;
    let png = image::open(fx.convert(&src, Target::Png)?)?.to_rgba8();
    assert_eq!((png.width(), png.height()), (1024, 512));
    assert_eq!(png.get_pixel(100, 100).0, [0, 0, 255, 255]);
    assert_eq!(png.get_pixel(900, 100).0[3], 0, "the linked file must not be drawn");

    let huge = fx.dir.join("huge.svg");
    fs::write(&huge, r#"<svg xmlns="http://www.w3.org/2000/svg" width="900000" height="900000"/>"#)?;
    assert!(image::open(fx.convert(&huge, Target::Png)?)?.width() <= 8192);
    Ok(())
}

#[test]
fn tables_become_json_with_their_headers() -> TestResult {
    let fx = Fixture::new("json")?;
    let src = fx.dir.join("a.csv");
    fs::write(&src, "الاسم,العدد,الرمز,الاسم,\nأحمد,5,007,x,y\nهدى\n")?;
    let json: serde_json::Value = serde_json::from_slice(&fs::read(fx.convert(&src, Target::Json)?)?)?;
    assert_eq!(
        json,
        serde_json::json!([
            {"الاسم": "أحمد", "العدد": 5, "الرمز": "007", "الاسم (2)": "x", "5": "y"},
            {"الاسم": "هدى", "العدد": "", "الرمز": "", "الاسم (2)": "", "5": ""},
        ])
    );
    Ok(())
}

#[test]
fn workbooks_survive_a_trip_through_json() -> TestResult {
    let fx = Fixture::new("trip")?;
    let src = fx.dir.join("book.json");
    fs::write(&src, r#"{"فواتير":[{"z":1,"a":"ب"},{"a":"ج","n":{"x":[1]}}],"Two/2":[{"q":true}]}"#)?;
    let xlsx = fx.convert(&src, Target::Xlsx)?;
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(fx.convert(&xlsx, Target::Json)?)?)?;
    assert_eq!(
        json,
        serde_json::json!({
            "فواتير": [{"z": 1, "a": "ب", "n": ""}, {"z": "", "a": "ج", "n": "{\"x\":[1]}"}],
            "Two_2": [{"q": "true"}],
        })
    );
    // Column order follows the file, not the alphabet.
    let csv = fx.convert(&src, Target::Csv)?;
    let first = fs::read_to_string(csv.join("فواتير.csv"))?;
    assert!(first.starts_with("\u{feff}z,a,n\r\n1,ب,\r\n"), "{first}");
    Ok(())
}

#[test]
fn config_files_convert_between_each_other() -> TestResult {
    let fx = Fixture::new("config")?;
    let src = fx.dir.join("app.toml");
    fs::write(&src, "name = \"محرر\"\nwhen = 2026-01-02\n[server]\nport = 80\non = true\n")?;
    let yaml = fx.convert(&src, Target::Yaml)?;
    let json = fx.convert(&yaml, Target::Json)?;
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&json)?)?;
    let expected = serde_json::json!({
        "name": "محرر", "when": "2026-01-02", "server": {"port": 80, "on": true},
    });
    assert_eq!(value, expected);
    let toml = fs::read_to_string(fx.convert(&json, Target::Toml)?)?;
    assert!(toml.contains("[server]") && toml.contains("محرر"), "{toml}");

    let refused = |name: &str, body: &str, target| -> Result<String, Box<dyn std::error::Error>> {
        let src = fx.dir.join(name);
        fs::write(&src, body)?;
        Ok(fx.convert(&src, target).err().map(|e| e.to_string()).unwrap_or_default())
    };
    assert!(refused("n.json", r#"{"a":{"b":1}}"#, Target::Csv)?.contains(NOT_A_TABLE));
    assert!(refused("l.json", "[1,2]", Target::Toml)?.contains(NOT_FOR_TOML));
    assert!(refused("nil.json", r#"{"a":null}"#, Target::Toml)?.contains(NOT_FOR_TOML));
    assert!(!refused("bad.json", "{", Target::Yaml)?.is_empty());
    Ok(())
}

#[test]
fn several_yaml_documents_become_a_list() -> TestResult {
    let fx = Fixture::new("yaml")?;
    let src = fx.dir.join("k.yaml");
    fs::write(&src, "a: 1\n---\na: 2\n1: no\n")?;
    let json: serde_json::Value = serde_json::from_slice(&fs::read(fx.convert(&src, Target::Json)?)?)?;
    assert_eq!(json[1]["a"], 2);
    assert_eq!(json[0], serde_json::json!({"a": 1}));
    Ok(())
}

#[test]
fn pages_never_carry_code_from_the_file() -> TestResult {
    let fx = Fixture::new("html")?;
    let attack = "<script>alert(1)</script>";
    let read = |src: &Path, target| -> Result<String, Box<dyn std::error::Error>> {
        Ok(fs::read_to_string(fx.convert(src, target)?)?)
    };
    let md = fx.dir.join("a.md");
    fs::write(
        &md,
        format!("# عنوان\n\n{attack}\n\nنص <b onclick=x>مهم</b> [l](javascript:alert) [ok](https://a.b/)\n\n|a|\n|-|\n|ب|\n"),
    )?;
    let csv = fx.dir.join("b.csv");
    fs::write(&csv, format!("a\n{attack}\n"))?;
    let txt = fx.dir.join("c.txt");
    fs::write(&txt, attack)?;
    for src in [&md, &csv, &txt] {
        for target in [Target::Html, Target::Pdf] {
            let page = read(src, target)?;
            assert!(!page.contains("<script") && !page.contains("onclick"), "{page}");
            assert!(page.contains("charset=\"utf-8\"") && page.contains("alert(1)"), "{page}");
        }
    }
    let page = read(&md, Target::Html)?;
    assert!(page.contains("<h1>عنوان</h1>") && page.contains("مهم") && page.contains("<table dir=\"auto\">"));
    assert!(!page.contains("javascript:") && page.contains("https://a.b/"), "{page}");
    Ok(())
}

#[test]
fn markdown_keeps_its_pictures_and_simple_html() -> TestResult {
    let fx = Fixture::new("md_pictures")?;
    let docs = fx.dir.join("a").join("docs");
    fs::create_dir_all(&docs)?;
    let dot = RgbImage::from_pixel(2, 2, Rgb([1, 2, 3]));
    dot.save(docs.join("my dot.png"))?;
    dot.save(fx.dir.join("a").join("up.png"))?;
    dot.save(fx.dir.join("far.png"))?;
    fs::write(docs.join("fake.png"), "secret")?;
    let page = |text: &str| -> Result<String, Box<dyn std::error::Error>> {
        let src = docs.join("p.md");
        fs::write(&src, text)?;
        let html = fs::read_to_string(fx.convert(&src, Target::Html)?)?;
        Ok(html.split_once("<body>").map(|(_, body)| body.to_owned()).unwrap_or_default())
    };
    for shown in [
        "![x](my%20dot.png)",
        "![x](../up.png)",
        "<img\n  src='my dot.png' width=\"20\" onerror=\"x()\">",
    ] {
        let page = page(shown)?;
        assert!(page.contains("src=\"data:image/png;base64,iVBOR"), "{page}");
        assert!(!page.contains("onerror"), "{page}");
    }
    let far = fx.dir.join("far.png").to_string_lossy().replace('\\', "/");
    for hidden in [
        "../../far.png", "fake.png", "gone.png", "https://a.b/c.png", "//a.b/c.png", &far, &format!("file:///{far}"),
        "data:image/svg+xml;base64,AAAA", "data:text/html;base64,AAAA",
    ] {
        let page = page(&format!("![كلام]({hidden})\n\n<img src=\"{hidden}\" alt=\"كلام\">"))?;
        assert!(!page.contains("<img") && page.matches("كلام").count() == 2, "{page}");
    }
    let page = page(
        "<p align=\"center\" class=x>أ &amp; ب > 1<br></p><!-- <b>سر</b> -->\n\n\
         <a href=\"java&#115;cript:x\">ر</a> <a href='javascript:x'>ز</a>\n\n\
         <table dir=rtl><tr><td colspan=2 onclick=\"a>b\">ج</td></tr></table>\n\n\
         - [x] تم\n\n> [!NOTE]\n> انتبه\n",
    )?;
    assert!(page.contains("<p align=\"center\">أ &amp; ب &gt; 1<br></p>"), "{page}");
    assert!(!page.contains("سر") && !page.contains("onclick") && !page.contains("href='"), "{page}");
    assert!(!page.contains("java&#115;") && !page.contains("javascript"), "{page}");
    assert!(page.contains("<table dir=\"rtl\"><tr><td colspan=\"2\">ج"), "{page}");
    assert!(page.contains("<ul dir=\"auto\">") && page.contains("markdown-alert-note"), "{page}");
    Ok(())
}

#[test]
fn text_fills_the_page_and_keeps_its_columns() -> TestResult {
    let fx = Fixture::new("text_page")?;
    let page = |text: &str| -> Result<String, Box<dyn std::error::Error>> {
        let src = fx.dir.join("t.txt");
        fs::write(&src, text)?;
        Ok(fs::read_to_string(fx.convert(&src, Target::Pdf)?)?)
    };
    assert!(page(&lines(&"س".repeat(90), 30))?.contains("<pre class=\"text\" style=\"font-size:10.3pt\">"));
    assert!(page(&lines(&"كلمة ".repeat(200), 5))?.contains("font-size:11.5pt"));
    assert!(page(&lines("name    size    date", 9))?.contains("class=\"text columns\""));
    assert_eq!(page("أ\n\u{c}ب")?.matches("<pre").count(), 2);
    assert!(page("")?.contains("<pre"));
    Ok(())
}

fn lines(line: &str, times: usize) -> String {
    format!("{line}\n").repeat(times)
}

#[test]
fn a_table_too_long_to_print_says_so() -> TestResult {
    let fx = Fixture::new("long")?;
    let src = fx.dir.join("long.csv");
    fs::write(&src, "1,2,3,4,5\n".repeat(50_000))?;
    let err = fx.convert(&src, Target::Pdf).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains(TOO_LONG_TO_PRINT), "{err}");
    Ok(())
}

#[cfg(windows)]
mod media {
    use windows::Foundation::TimeSpan;
    use windows::Media::Editing::{MediaClip, MediaComposition};
    use windows::Storage::StorageFile;
    use windows::core::HSTRING;

    use super::*;

    /// Server editions, such as the CI machines, ship without Media Foundation.
    fn skipped(err: &str) -> bool {
        let skip = std::env::var_os("CI").is_some() && !Path::new(r"C:\Windows\System32\mfplat.dll").exists();
        if skip {
            eprintln!("SKIPPED: no Media Foundation on this machine: {err}");
        }
        skip
    }

    fn tone(path: &Path, seconds: u32) -> TestResult {
        const RATE: u32 = 44_100;
        let bytes = RATE * seconds * 2;
        let mut wav = Vec::from(*b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(bytes.to_le_bytes());
        for i in 0..RATE * seconds {
            let wave = (f64::from(i) * 440.0 * std::f64::consts::TAU / f64::from(RATE)).sin();
            wav.extend(((wave * 9000.0) as i16).to_le_bytes());
        }
        fs::write(path, wav)?;
        Ok(())
    }

    /// Some headers give a rounded length, so count the samples of an uncompressed copy.
    fn seconds(fx: &Fixture, path: &Path) -> Result<f64, Box<dyn std::error::Error>> {
        const HIGH_QUALITY_BYTES_PER_SECOND: f64 = 48_000.0 * 2.0 * 2.0;
        let wav = if path.extension().is_some_and(|e| e == "wav") {
            path.to_path_buf()
        } else {
            fx.convert(path, Target::Wav)?
        };
        Ok(fs::metadata(wav)?.len() as f64 / HIGH_QUALITY_BYTES_PER_SECOND)
    }

    #[test]
    fn sound_converts_between_every_offered_format() -> TestResult {
        let fx = Fixture::new("sound")?;
        let wav = fx.dir.join("نغمة.wav");
        tone(&wav, 2)?;
        for first in targets_for(&wav) {
            let made = match fx.convert(&wav, first) {
                Err(err) if skipped(&err.to_string()) => return Ok(()),
                made => made.map_err(|e| format!("wav -> {first:?}: {e}"))?,
            };
            assert!((seconds(&fx, &made)? - 2.0).abs() < 0.3, "{first:?}: {}", seconds(&fx, &made)?);
            for next in targets_for(&made) {
                let again = fx.convert(&made, next).map_err(|e| format!("{first:?} -> {next:?}: {e}"))?;
                assert!((seconds(&fx, &again)? - 2.0).abs() < 0.3, "{first:?} -> {next:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_stopped_or_failed_sound_leaves_no_file() -> TestResult {
        let fx = Fixture::new("stop")?;
        let wav = fx.dir.join("long.wav");
        tone(&wav, 300)?;
        let mut calls = 0;
        let res = fx.convert_until(&wav, Target::Mp3, |_, _| {
            calls += 1;
            calls < 3
        });
        if res.as_ref().is_err_and(|e| skipped(&e.to_string())) {
            return Ok(());
        }
        assert!(matches!(res, Err(DocError::RenderCancelled)), "{res:?}");
        let broken = fx.dir.join("bad.mp3");
        fs::write(&broken, "not a song")?;
        assert!(fx.convert(&broken, Target::Wav).is_err());
        assert_eq!(fx.names()?, ["bad.mp3", "long.wav"]);
        Ok(())
    }

    #[test]
    fn video_keeps_its_size_and_gives_up_its_frame() -> TestResult {
        let fx = Fixture::new("video")?;
        let red = fx.dir.join("red.png");
        RgbImage::from_pixel(640, 360, Rgb([220, 20, 20])).save(&red)?;
        let mp4 = fx.dir.join("film.mp4");
        fs::write(&mp4, [])?;
        let made = || -> windows::core::Result<()> {
            let image = StorageFile::GetFileFromPathAsync(&HSTRING::from(red.as_os_str()))?.join()?;
            let clip = MediaClip::CreateFromImageFileAsync(&image, TimeSpan { Duration: 20_000_000 })?;
            let film = MediaComposition::new()?;
            film.Clips()?.Append(&clip.join()?)?;
            let out = StorageFile::GetFileFromPathAsync(&HSTRING::from(mp4.as_os_str()))?;
            film.RenderToFileAsync(&out.join()?)?.join()?;
            Ok(())
        };
        if let Err(err) = made() {
            return if skipped(&err.to_string()) { Ok(()) } else { Err(err.into()) };
        }
        let wmv = fx.convert(&mp4, Target::Wmv)?;
        let back = fx.convert(&wmv, Target::Mp4)?;
        for film in [&mp4, &wmv, &back] {
            assert!((seconds(&fx, film)? - 2.0).abs() < 0.3, "{film:?}");
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(film.as_os_str()))?.join()?;
            let info = file.Properties()?.GetVideoPropertiesAsync()?.join()?;
            assert_eq!((info.Width()?, info.Height()?), (1280, 720), "{film:?}");
        }
        let frame = match thumbnail(&fx.pdf, &mp4, 240) {
            // The server edition on the CI machines converts videos but draws no picture of them.
            Err(err) if std::env::var_os("CI").is_some() => {
                eprintln!("SKIPPED: no video thumbnail on this machine: {err}");
                return Ok(());
            }
            made => image::load_from_memory(&made?)?.to_rgb8(),
        };
        assert!(frame.width() <= 240);
        let [r, g, _] = frame.get_pixel(frame.width() / 2, frame.height() / 2).0;
        assert!(r > 150 && g < 90, "{r} {g}");
        Ok(())
    }

    #[test]
    fn windows_decodes_camera_pictures() -> TestResult {
        let fx = Fixture::new("photo")?;
        // JPEG XR is the one type of this family that every Windows can also write.
        let jxr = fx.dir.join("a.jxr");
        write_jxr(&jxr)?;
        for target in targets_for(&jxr) {
            let out = fx.convert(&jxr, target).map_err(|e| format!("{target:?}: {e}"))?;
            if target != Target::Pdf {
                let back = image::open(&out)?.to_rgb8();
                assert_eq!((back.width(), back.height()), (64, 32));
                let [r, g, _] = back.get_pixel(32, 16).0;
                assert!(r > 180 && g < 60, "{target:?}: {r} {g}");
            }
        }
        let fake = fx.dir.join("b.heic");
        fs::write(&fake, "not a picture")?;
        let err = fx.convert(&fake, Target::Jpg).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains(CODEC_MISSING), "{err}");
        Ok(())
    }

    fn write_jxr(path: &Path) -> TestResult {
        use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
        use windows::Storage::FileAccessMode;
        fs::write(path, [])?;
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let stream = file.OpenAsync(FileAccessMode::ReadWrite)?.join()?;
        let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegXREncoderId()?, &stream)?.join()?;
        let pixels = [220, 20, 20, 255].repeat(64 * 32);
        encoder.SetPixelData(
            BitmapPixelFormat::Rgba8, BitmapAlphaMode::Ignore, 64, 32, 96.0, 96.0, &pixels,
        )?;
        encoder.FlushAsync()?.join()?;
        Ok(())
    }
}

#[test]
fn everyday_files_work_without_the_extra_formats() {
    let everyday = |ext: &str| !is_extra(Path::new(&format!("a.{ext}")));
    for ext in ["pdf", "docx", "xlsx", "pptx", "csv", "md", "txt", "png", "JPG", "webp", "json"] {
        assert!(everyday(ext), "{ext}");
        let offered = common_targets(&[PathBuf::from(format!("a.{ext}"))], false);
        assert!(!offered.is_empty(), "{ext}");
        assert!(offered.iter().all(|t| !t.is_extra()), "{ext}: {offered:?}");
    }
    for ext in ["mp4", "mp3", "heic", "cr2", "svg", "yaml", "toml", "dds"] {
        assert!(!everyday(ext), "{ext}");
    }
}
