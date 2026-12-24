//! Sound, video and camera pictures, through the decoders Windows already has.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use doc_core::{DocError, DocResult};
use image::{DynamicImage, RgbaImage};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Media::MediaProperties::{
    AudioEncodingQuality, MediaEncodingProfile, VideoEncodingQuality,
};
use windows::Media::Transcoding::{MediaTranscoder, TranscodeFailureReason};
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailType};
use windows::Storage::StorageFile;
use windows::Storage::Streams::DataReader;
use windows::core::{Error, HSTRING};
use windows_future::{AsyncActionProgressHandler, AsyncStatus};

use crate::{CODEC_MISSING, Progress, Target, engine_error, step};

const POLL: Duration = Duration::from_millis(100);
const CANCEL_WAIT: Duration = Duration::from_secs(5);
const MAX_PIXELS: u64 = 200_000_000;

fn explain(err: Error) -> DocError {
    // No component for this picture, no codec for this stream, or an unknown container.
    const NO_DECODER: [u32; 3] = [0x8898_2F50, 0xC00D_5212, 0xC00D_36C4];
    if NO_DECODER.contains(&err.code().0.cast_unsigned()) {
        engine_error(CODEC_MISSING)
    } else {
        DocError::CorruptedDocument { detail: err.to_string() }
    }
}

fn storage_file(path: &Path) -> DocResult<StorageFile> {
    let path = HSTRING::from(std::path::absolute(path)?.as_os_str());
    StorageFile::GetFileFromPathAsync(&path).and_then(|op| op.join()).map_err(explain)
}

pub fn decode_photo(src: &Path) -> DocResult<RgbaImage> {
    let file = storage_file(src)?;
    let decode = || -> Result<Option<RgbaImage>, Error> {
        let stream = file.OpenReadAsync()?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (width, height) = (decoder.OrientedPixelWidth()?, decoder.OrientedPixelHeight()?);
        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Ok(None);
        }
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Rgba8,
                BitmapAlphaMode::Straight,
                &BitmapTransform::new()?,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::ColorManageToSRgb,
            )?
            .join()?
            .DetachPixelData()?;
        Ok(RgbaImage::from_raw(width, height, pixels.to_vec()))
    };
    decode().map_err(explain)?.ok_or_else(|| engine_error("picture size"))
}

/// A frame of the video or the cover of the song, as Explorer shows it.
pub fn cover(src: &Path, width_px: u32) -> DocResult<DynamicImage> {
    let file = storage_file(src)?;
    let load = || -> Result<Vec<u8>, Error> {
        let thumb = file
            .GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::SingleItem, width_px)?
            .join()?;
        if thumb.Type()? != ThumbnailType::Image {
            return Ok(Vec::new());
        }
        let size = u32::try_from(thumb.Size()?).unwrap_or(0);
        let reader = DataReader::CreateDataReader(&thumb)?;
        let mut bytes = vec![0; reader.LoadAsync(size)?.join()? as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    image::load_from_memory(&load().map_err(explain)?).map_err(engine_error)
}

/// Convert into `out`, which must exist already.
pub fn transcode(
    src: &Path,
    target: Target,
    out: &Path,
    progress: &mut Progress<'_>,
) -> DocResult<()> {
    step(progress, 0, 100)?;
    // Sound must not use `Auto`: Microsoft documents it as unsupported for sound files.
    let sound = AudioEncodingQuality::High;
    let profile = match target {
        Target::Mp3 => MediaEncodingProfile::CreateMp3(sound),
        Target::M4a => MediaEncodingProfile::CreateM4a(sound),
        Target::Wav => MediaEncodingProfile::CreateWav(sound),
        Target::Flac => MediaEncodingProfile::CreateFlac(sound),
        Target::Wma => MediaEncodingProfile::CreateWma(sound),
        Target::Wmv => MediaEncodingProfile::CreateWmv(VideoEncodingQuality::Auto),
        _ => MediaEncodingProfile::CreateMp4(VideoEncodingQuality::Auto),
    }
    .map_err(explain)?;
    let (from, to) = (storage_file(src)?, storage_file(out)?);
    let prepare = |on_graphics_card: bool| {
        let transcoder = MediaTranscoder::new()?;
        transcoder.SetHardwareAccelerationEnabled(on_graphics_card)?;
        transcoder.PrepareFileTranscodeAsync(&from, &to, &profile)?.join()
    };
    let mut ready = prepare(true).map_err(explain)?;
    if !ready.CanTranscode().map_err(explain)? {
        // Graphics cards refuse some sizes and formats that the processor accepts.
        ready = prepare(false).map_err(explain)?;
    }
    if !ready.CanTranscode().map_err(explain)? {
        let reason = ready.FailureReason().map_err(explain)?;
        return Err(if reason == TranscodeFailureReason::CodecNotFound {
            engine_error(CODEC_MISSING)
        } else {
            DocError::CorruptedDocument { detail: format!("transcoding refused: {}", reason.0) }
        });
    }

    let percent = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&percent);
    let work = ready.TranscodeAsync().map_err(explain)?;
    work.SetProgress(&AsyncActionProgressHandler::new(move |_, value: windows::core::Ref<'_, f64>| {
        seen.store((*value).clamp(0.0, 100.0) as usize, Ordering::Relaxed);
        Ok(())
    }))
    .map_err(explain)?;
    while work.Status().map_err(explain)? == AsyncStatus::Started {
        if let Err(cancelled) = step(progress, percent.load(Ordering::Relaxed).min(99), 100) {
            let _ = work.Cancel();
            // Windows holds the file open until it has really stopped.
            let since = Instant::now();
            while work.Status().is_ok_and(|s| s == AsyncStatus::Started)
                && since.elapsed() < CANCEL_WAIT
            {
                std::thread::sleep(POLL);
            }
            return Err(cancelled);
        }
        std::thread::sleep(POLL);
    }
    work.GetResults().map_err(explain)?;
    step(progress, 100, 100)
}
