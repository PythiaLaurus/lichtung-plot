use std::{fs, io::Cursor};

use lichtung_plot::{composition::ImageAsset, layout::Rect};

use super::{diagnostics, LocalLatexError, Tool};

const PIXELS_PER_BP: i32 = 10;
const PEN_BP: i32 = 72;

pub(super) fn convert(tool: &Tool, px_per_bp: f64) -> Result<(ImageAsset, Rect), LocalLatexError> {
    let crop = bounds(tool)?;
    let report = ghostscript(
        tool,
        ["-sDEVICE=pngalpha", "-sOutputFile=page-%d.png"],
        (crop.width, crop.height),
        (-crop.left, -crop.bottom),
    )?;
    if !report.is_empty() || tool.dir.join("page-2.png").exists() {
        return Err(tool.error(format!(
            "expected one PNG and no conversion warnings: {report}"
        )));
    }
    let bytes = fs::read(tool.dir.join("page-1.png"))
        .map_err(|err| tool.error(format!("reading converted PNG: {err}")))?;
    check_alpha(tool, &bytes, &crop)?;
    let asset = ImageAsset::from_png_bytes(&bytes).map_err(|err| tool.error(err))?;
    // PDF is y-up. The first PNG row represents the TOP of this crop.
    let viewport = Rect::new(
        f64::from(crop.left) * px_per_bp,
        -f64::from(crop.bottom + crop.height) * px_per_bp,
        f64::from(crop.width) * px_per_bp,
        f64::from(crop.height) * px_per_bp,
    )?;
    Ok((asset, viewport))
}

fn ghostscript(
    tool: &Tool,
    [device, option]: [&str; 2],
    (width, height): (i32, i32),
    (pen_x, pen_y): (i32, i32),
) -> Result<String, LocalLatexError> {
    // FIXEDMEDIA replaces the nominal PDF page clip. Install a translation
    // in PDF units (PageOffset's y convention differs between devices).
    let (dx, dy) = (pen_x - PEN_BP, pen_y - PEN_BP);
    let output = tool.run(&[
        "-q",
        "-dSAFER",
        "-dBATCH",
        "-dNOPAUSE",
        "-dPDFSTOPONERROR",
        "-dPDFSTOPONWARNING",
        "-dFIXEDMEDIA",
        &format!("-r{}", 72 * PIXELS_PER_BP),
        &format!("-g{}x{}", width * PIXELS_PER_BP, height * PIXELS_PER_BP),
        device,
        option,
        "-c",
        &format!("<</Install {{{dx} {dy} translate}}>>setpagedevice"),
        "-f",
        "formula.pdf",
    ])?;
    if !output.status.success() || !output.stdout.is_empty() {
        return Err(tool.error(format!("{device} conversion: {}", diagnostics(&output))));
    }
    Ok(String::from_utf8_lossy(&output.stderr).into_owned())
}

/// Integer bp, relative to the TeX pen.
struct Crop {
    left: i32,
    bottom: i32,
    width: i32,
    height: i32,
    empty: bool,
}

fn bounds(tool: &Tool) -> Result<Crop, LocalLatexError> {
    // A bounding device needs no page-sized pixel allocation. Cover the
    // full signed 32-bit XDV sp range (less than 32768 bp each way), even
    // for disconnected marks well outside a zero-width or smashed box.
    const CENTER: i32 = 40_000;
    const SIDE: i32 = 2 * CENTER;
    let report = ghostscript(
        tool,
        ["-sDEVICE=bbox", "-dWhiteIsOpaque=true"],
        (SIDE, SIDE),
        (CENTER, CENTER),
    )?;
    let invalid = || tool.error(format!("expected one unclipped PDF bounding box: {report}"));
    let mut lines = report.lines();
    let mut fields = lines
        .next()
        .and_then(|line| line.strip_prefix("%%BoundingBox: "))
        .ok_or_else(invalid)?
        .split_whitespace();
    let mut numbers = [0; 4];
    for n in &mut numbers {
        *n = fields
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(invalid)?;
    }
    if fields.next().is_some()
        || !lines
            .next()
            .is_some_and(|line| line.starts_with("%%HiResBoundingBox:"))
        || lines.next().is_some()
    {
        return Err(invalid());
    }
    let empty = numbers == [0; 4];
    let [left, bottom, right, top] = if empty { [CENTER; 4] } else { numbers };
    if !(0 < left && left <= right && right < SIDE && 0 < bottom && bottom <= top && top < SIDE) {
        return Err(invalid());
    }
    // Round outwards and leave a transparent guard for rasterization.
    let width = right - left + 2;
    let height = top - bottom + 2;
    let samples = i64::from(width) * i64::from(height) * i64::from(PIXELS_PER_BP).pow(2);
    if samples > 16_777_216 {
        return Err(tool.error(format!("formula PNG too large: {samples} pixels")));
    }
    Ok(Crop {
        left: left - CENTER - 1,
        bottom: bottom - CENTER - 1,
        width,
        height,
        empty,
    })
}

fn check_alpha(tool: &Tool, bytes: &[u8], crop: &Crop) -> Result<(), LocalLatexError> {
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(|err| tool.error(err))?;
    let (width, height) = reader.info().size();
    if reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
        || i32::try_from(width) != Ok(crop.width * PIXELS_PER_BP)
        || i32::try_from(height) != Ok(crop.height * PIXELS_PER_BP)
    {
        return Err(tool.error(format!(
            "unexpected converted PNG format or size: {width}x{height}"
        )));
    }
    let mut empty = true;
    for y in 0..height {
        let row = reader
            .next_row()
            .map_err(|err| tool.error(err))?
            .ok_or_else(|| tool.error("short PNG"))?;
        for (x, pixel) in row.data().chunks_exact(4).enumerate() {
            if pixel[3] != 0 {
                empty = false;
                if x == 0 || y == 0 || x + 1 == width as usize || y + 1 == height {
                    return Err(tool.error("possible clipping at formula PNG boundary"));
                }
            }
        }
    }
    if empty != crop.empty {
        return Err(tool.error("PDF and transparent PNG disagree about empty ink"));
    }
    Ok(())
}
