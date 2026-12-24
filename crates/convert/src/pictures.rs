//! Reading pictures and writing them in another format.

use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use doc_core::{DocError, DocResult};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageFormat, ImageReader, RgbImage, RgbaImage,
};
use resvg::{tiny_skia, usvg};

use crate::{Kind, Target, engine_error, kind_of, windows_media};

const JPEG_QUALITY: u8 = 92;
/// Longest page side when an image becomes a PDF: A4 height in points.
const IMAGE_PAGE_MAX_PT: f32 = 842.0;
const ICON_SIZES: [u32; 5] = [256, 64, 48, 32, 16];
/// A drawing has no pixels of its own: small ones are enlarged, huge ones would fill the memory.
const SVG_MIN_SIDE: f32 = 1024.0;
const SVG_MAX_SIDE: f32 = 4096.0;

pub fn convert(src: &Path, target: Target) -> DocResult<Vec<u8>> {
    let (img, lossy) = load(src)?;
    match target {
        Target::Pdf => to_pdf(&img, lossy),
        Target::Ico => to_icon(&img),
        _ => encode(&img, target),
    }
}

/// The upright picture, and whether it came from a JPEG. Animations give their first frame.
pub fn load(src: &Path) -> DocResult<(DynamicImage, bool)> {
    match kind_of(src) {
        Some(Kind::Svg) => return Ok((draw_svg(src)?, false)),
        Some(Kind::Photo) => return Ok((windows_media::decode_photo(src)?.into(), true)),
        _ => {}
    }
    let corrupted = |err: image::ImageError| DocError::CorruptedDocument { detail: err.to_string() };
    let reader = ImageReader::open(src)?.with_guessed_format()?;
    let format = reader.format();
    let mut decoder = reader.into_decoder().map_err(corrupted)?;
    let orientation = decoder.orientation().map_err(corrupted)?;
    let mut img = DynamicImage::from_decoder(decoder).map_err(corrupted)?;
    img.apply_orientation(orientation);
    if matches!(format, Some(ImageFormat::OpenExr | ImageFormat::Hdr)) {
        img = from_linear_light(&img);
    }
    Ok((img, format == Some(ImageFormat::Jpeg)))
}

/// HDR files store light, not screen colours; without this they come out far too dark.
fn from_linear_light(img: &DynamicImage) -> DynamicImage {
    let mut light = img.to_rgba32f();
    for px in light.pixels_mut() {
        for c in &mut px.0[..3] {
            *c = c.clamp(0.0, 1.0).powf(1.0 / 2.2);
        }
    }
    DynamicImage::from(light).to_rgba8().into()
}

fn draw_svg(src: &Path) -> DocResult<DynamicImage> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    let mut options = usvg::Options { fontdb: Arc::clone(fonts), ..usvg::Options::default() };
    // A drawing from the internet must not pull other files of this computer into the result.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_data(&fs::read(src)?, &options)
        .map_err(|err| DocError::CorruptedDocument { detail: err.to_string() })?;
    let size = tree.size();
    let longest = size.width().max(size.height());
    let scale = (SVG_MIN_SIDE / longest).max(1.0).min(SVG_MAX_SIDE / longest);
    let side = |length: f32| (length * scale).round().max(1.0) as u32;
    let mut canvas = tiny_skia::Pixmap::new(side(size.width()), side(size.height()))
        .ok_or_else(|| engine_error("drawing size"))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut canvas.as_mut());
    let pixels = canvas.pixels().iter().flat_map(|px| {
        let c = px.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    RgbaImage::from_raw(canvas.width(), canvas.height(), pixels.collect())
        .map(DynamicImage::from)
        .ok_or_else(|| engine_error("drawing size"))
}

pub fn encode(img: &DynamicImage, target: Target) -> DocResult<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    match target {
        Target::Jpg => on_white(img)
            .write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)),
        // Many programs show a transparent BMP as black.
        Target::Bmp => on_white(img).write_to(&mut out, ImageFormat::Bmp),
        // WebP and GIF hold 8-bit colour only.
        Target::Webp => img.to_rgba8().write_to(&mut out, ImageFormat::WebP),
        Target::Gif => img.to_rgba8().write_to(&mut out, ImageFormat::Gif),
        Target::Tiff => img.write_to(&mut out, ImageFormat::Tiff),
        _ => img.write_to(&mut out, ImageFormat::Png),
    }
    .map_err(engine_error)?;
    Ok(out.into_inner())
}

/// Windows expects square icons in several sizes.
fn to_icon(img: &DynamicImage) -> DocResult<Vec<u8>> {
    let mut frames = Vec::with_capacity(ICON_SIZES.len());
    for side in ICON_SIZES {
        let small = img.resize(side, side, image::imageops::FilterType::Lanczos3).to_rgba8();
        let mut square = RgbaImage::new(side, side);
        let (x, y) = ((side - small.width()) / 2, (side - small.height()) / 2);
        image::imageops::replace(&mut square, &small, i64::from(x), i64::from(y));
        let frame = IcoFrame::as_png(&square, side, side, ExtendedColorType::Rgba8);
        frames.push(frame.map_err(engine_error)?);
    }
    let mut out = Vec::new();
    IcoEncoder::new(&mut out).encode_images(&frames).map_err(engine_error)?;
    Ok(out)
}

/// JPG and PDF pictures have no transparency; without this, clear areas turn black.
fn on_white(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| {
            let blended = u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a));
            u8::try_from(blended / 255).unwrap_or(u8::MAX)
        };
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

fn to_pdf(img: &DynamicImage, lossy: bool) -> DocResult<Vec<u8>> {
    use lopdf::{Document, Object, Stream, dictionary};
    let (w, h) = (img.width() as f32, img.height() as f32);
    // 96 DPI, shrunk so a phone photo does not become a poster.
    let scale = (IMAGE_PAGE_MAX_PT / w.max(h)).min(0.75);
    let size = (w * scale, h * scale);

    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "ColorSpace" => "DeviceRGB",
        "Width" => i64::from(img.width()), "Height" => i64::from(img.height()),
        "BitsPerComponent" => 8,
    };
    let picture = if lossy {
        dict.set("Filter", "DCTDecode");
        Stream::new(dict, encode(img, Target::Jpg)?).with_compression(false)
    } else {
        Stream::new(dict, on_white(img).into_raw())
    };

    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let empty = doc.add_object(Stream::new(dictionary! {}, Vec::new()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => empty,
        "MediaBox" => vec![0.into(), 0.into(), size.0.into(), size.1.into()],
    });
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::from(page)] }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    doc.insert_image(page, picture, (0.0, 0.0), size).map_err(engine_error)?;
    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}
