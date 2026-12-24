//! Sound, video and camera files are decoded by Windows; elsewhere they are never offered.

use std::path::Path;

use doc_core::{DocResult, DocError};
use image::{DynamicImage, RgbaImage};

use crate::{CODEC_MISSING, Progress, Target, engine_error};

fn missing() -> DocError {
    engine_error(CODEC_MISSING)
}

pub fn decode_photo(_src: &Path) -> DocResult<RgbaImage> {
    Err(missing())
}

pub fn cover(_src: &Path, _width_px: u32) -> DocResult<DynamicImage> {
    Err(missing())
}

pub fn transcode(_: &Path, _: Target, _: &Path, _: &mut Progress<'_>) -> DocResult<()> {
    Err(missing())
}
