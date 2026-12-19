//! Delivery of independent images in occurrence order.

use std::{
    collections::HashMap,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use zip::{write::FileOptions, CompressionMethod, ZipWriter};

use super::{
    format::Encoding, publication, value::complete_suffix, Format, Pages, PngOptions, PngSizing,
    Publication,
};
use crate::{
    errors::{ErrorContext, OperationEffect, OperationFailure, OperationPhase},
    operation::{self, OperationOptions},
    orchestrator::{publication_destination, write_atomic},
    Error, Output, Result,
};

/// A ZIP of independent images and a versioned, ordered `manifest.json`.
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct ArchiveOptions {
    pub(in crate::output) format: Format,
}

impl ArchiveOptions {
    /// Encode each occurrence with the specified single-image format.
    pub fn images(format: impl Into<Format>) -> Self {
        Self {
            format: format.into(),
        }
    }
}

impl Default for ArchiveOptions {
    fn default() -> Self {
        Self::images(Format::png())
    }
}

impl From<ArchiveOptions> for Publication<'_> {
    fn from(options: ArchiveOptions) -> Self {
        Self::Archive(options)
    }
}

impl Pages {
    pub(super) fn check_images(&self) -> Result<()> {
        if self.bookmarks().is_empty() {
            Ok(())
        } else {
            Err(Error::Data(
                "independent images do not support document bookmarks".into(),
            ))
        }
    }

    /// Atomically install a ZIP of PNG pages.
    pub fn archive(&self, path: impl AsRef<Path>) -> Result<()> {
        self.archive_with_options(path, ArchiveOptions::default())
    }

    /// Atomically install a ZIP with one image per occurrence.
    pub fn archive_with_options(
        &self,
        path: impl AsRef<Path>,
        options: ArchiveOptions,
    ) -> Result<()> {
        self.save_with(path, options)
    }

    /// Install one file per occurrence. All destinations are checked before
    /// the first installation. Earlier installations survive a later failure.
    pub fn write_sequence(
        &self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
        format: impl Into<Format>,
    ) -> Result<()> {
        self.write_sequence_with_operation(paths, format, &OperationOptions::default())
    }

    /// Publish independent files under a single cancellation scope.
    pub fn write_sequence_with_operation(
        &self,
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
        format: impl Into<Format>,
        options: &OperationOptions,
    ) -> Result<()> {
        let format = format.into();
        operation::run(options, || {
            self.check_images()?;
            format.validate_single()?;
            let outputs = self.freeze()?;
            let defaults = self.raster_defaults().collect::<Vec<_>>();
            write_sequence(&outputs, paths, &format, Some(&defaults))
        })
    }
}

// Resolve the same parent as atomic installation, including symlinks and
// `..`. Reserve names even if no file exists yet. Also check existing aliases.
fn destinations(
    paths: impl IntoIterator<Item = impl AsRef<Path>>,
    count: usize,
    suffixes: &[&str],
) -> Result<Vec<PathBuf>> {
    let mut targets = Vec::with_capacity(count);
    for (index, path) in paths.into_iter().take(count + 1).enumerate() {
        if index == count {
            return Err(Error::Data(
                format!("expected {count} output paths, got more").into(),
            ));
        }
        let target = publication_destination(&complete_suffix(path.as_ref(), suffixes)?)?;
        targets.push(target);
    }
    if targets.len() != count {
        return Err(Error::Data(
            format!("expected {count} output paths, got {}", targets.len()).into(),
        ));
    }
    check_names(&targets)?;
    Ok(targets)
}

// Probe leaf equivalence in a private sibling directory. This also handles
// not-yet-created targets on case-insensitive or normalizing filesystems,
// without guessing a Unicode mapping or opening any destination for writing.
fn check_names(targets: &[PathBuf]) -> Result<()> {
    let mut folders = HashMap::new();
    let mut files = HashMap::new();
    for (index, target) in targets.iter().enumerate() {
        let parent = target.parent().expect("validated destination");
        #[cfg(unix)]
        let directory = identity(parent)?;
        #[cfg(not(unix))]
        let directory = parent;
        folders
            .entry(directory)
            .or_insert_with(Vec::new)
            .push((index, target));
        match identity(target) {
            Ok(id) => {
                if let Some(previous) = files.insert(id, index) {
                    return Err(conflict(previous, index, target));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    for entries in folders.values().filter(|entries| entries.len() > 1) {
        let parent = entries[0].1.parent().expect("validated destination");
        let probe = tempfile::tempdir_in(parent)?;
        let mut names = HashMap::new();
        for &(index, target) in entries {
            let name = target.file_name().expect("validated destination");
            let path = probe.path().join(name);
            match std::fs::File::create_new(&path) {
                Ok(_) => {
                    names.insert(identity(&path)?, index);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if let Some(previous) = names.get(&identity(&path)?) {
                        return Err(conflict(*previous, index, target));
                    }
                    return Err(error.into());
                }
                Err(error) => return Err(error.into()),
            }
        }
        probe.close()?;
    }
    Ok(())
}

#[cfg(unix)]
fn identity(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata()?;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize()
}

fn conflict(previous: usize, index: usize, target: &Path) -> Error {
    Error::Data(
        format!(
            "output paths {} and {} conflict at {}",
            previous + 1,
            index + 1,
            target.display()
        )
        .into(),
    )
}

// Pages retains each occurrence's original receiver policy. Frozen frame
// outputs without an explicit policy use the ordinary Output default.
fn sampling(
    count: usize,
    defaults: Option<&[PngSizing]>,
) -> Result<impl Fn(usize) -> PngSizing + '_> {
    if defaults.is_some_and(|sizes| sizes.len() != count) {
        return Err(Error::Data(
            "expected one sampling default per image".into(),
        ));
    }
    Ok(move |index| defaults.map_or_else(|| PngOptions::default().sizing, |sizes| sizes[index]))
}

pub(crate) fn write_sequence(
    outputs: &[Output],
    paths: impl IntoIterator<Item = impl AsRef<Path>>,
    format: &Format,
    defaults: Option<&[PngSizing]>,
) -> Result<()> {
    format.validate_single()?;
    let sampling = sampling(outputs.len(), defaults)?;
    let targets = operation::external(|| destinations(paths, outputs.len(), format.suffixes()))?;
    for (index, (output, target)) in outputs.iter().zip(&targets).enumerate() {
        let result = publication::encode(output, format, sampling(index)).and_then(|bytes| {
            operation::phase(OperationPhase::Install)?;
            write_atomic(target, &bytes)
        });
        if let Err(cause) = result {
            let phase = operation::current_phase().unwrap_or(OperationPhase::Write);
            return Err(Error::Operation(Box::new(OperationFailure::new(
                phase,
                ErrorContext::new()
                    .with_operation(phase)
                    .with_path(target.clone()),
                OperationEffect::SequencePartial {
                    installed: targets[..index].to_vec(),
                    failed_index: index,
                    failed_path: target.clone(),
                },
                cause,
            ))));
        }
    }
    Ok(())
}

fn seconds(duration: Duration) -> String {
    let nanos = duration.as_nanos();
    let (mut divisor, mut remainder) = (1_000_000_000, nanos);
    while remainder != 0 {
        (divisor, remainder) = (remainder, divisor % remainder);
    }
    format!("{}/{}", nanos / divisor, 1_000_000_000 / divisor)
}

fn dimensions(
    output: &Output,
    format: &Format,
    default: PngSizing,
) -> Result<(Value, Value, &'static str)> {
    let size = format.region.resolve(output.scene())?.size;
    let pixels = |sizing| {
        let (w, h) = size.raster_dimensions(sizing)?;
        Ok((Value::from(w), Value::from(h), "px"))
    };
    match format.encoding {
        Encoding::Svg | Encoding::Svgz | Encoding::Html => {
            let (w, h) = size.dimensions()?;
            Ok((w.into(), h.into(), "css_px"))
        }
        Encoding::Pdf | Encoding::Ps | Encoding::Eps => {
            let (w, h) = size.point_dimensions()?;
            Ok((w.into(), h.into(), "pt"))
        }
        Encoding::Pictex(..) => {
            let (w, h) = size.point_dimensions()?;
            Ok((w.into(), h.into(), "bp"))
        }
        Encoding::Pict => {
            let (w, h) = size.raster_dimensions(PngSizing::Source)?;
            Ok((w.into(), h.into(), "quickdraw"))
        }
        Encoding::Emf(_) => {
            let (w, h) = size.dimensions()?;
            // Same operation order and grid rounding as metafile::emf.
            let grid = |v: f64| (v * (2540. / 96.)).round();
            Ok((grid(w).into(), grid(h).into(), "0.01mm"))
        }
        Encoding::Wmf(_, per_inch) => {
            let (w, h) = size.dimensions()?;
            let grid = |v: f64| (v * f64::from(per_inch) / 96.).round();
            Ok((grid(w).into(), grid(h).into(), "wmf"))
        }
        Encoding::Png
        | Encoding::Gif
        | Encoding::Jpeg(_)
        | Encoding::Tiff(_)
        | Encoding::Webp(_) => pixels(format.png_options(default).sizing),
        Encoding::Rgba
        | Encoding::Avif(_)
        | Encoding::Jp2(_)
        | Encoding::Psd(_)
        | Encoding::Bmp(_)
        | Encoding::Sgi(_)
        | Encoding::Ppm(_) => pixels(format.png_options(PngSizing::Source).sizing),
    }
}

fn zip_error(error: zip::result::ZipError) -> Error {
    match error {
        zip::result::ZipError::Io(cause) => Error::Io(cause),
        other => Error::Render(format!("image archive: {other}").into()),
    }
}

fn write_member(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    name: &str,
    output: &Output,
    format: &Format,
    default: PngSizing,
) -> Result<Value> {
    let bytes = publication::encode(output, format, default)?;
    let (width, height, unit) = dimensions(output, format, default)?;
    let stored = FileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file(name, stored.large_file(bytes.len() >= u32::MAX as usize))
        .map_err(zip_error)?;
    zip.write_all(&bytes)?;
    let mut item = json!({
        "name": name, "width": width, "height": height, "unit": unit,
        "mime": format.mime_type(), "sha256": format!("{:x}", Sha256::digest(&bytes)),
    });
    if let Some(encoding) = format.content_encoding() {
        item["content_encoding"] = encoding.into();
    }
    if let Encoding::Wmf(_, units) = format.encoding {
        item["units_per_inch"] = units.into();
    }
    Ok(item)
}

pub(crate) fn archive(
    outputs: &[Output],
    durations: Option<&[Duration]>,
    options: &ArchiveOptions,
    defaults: Option<&[PngSizing]>,
) -> Result<Arc<[u8]>> {
    let format = &options.format;
    format.validate_single()?;
    let sampling = sampling(outputs.len(), defaults)?;
    if outputs.is_empty()
        || durations
            .is_some_and(|times| times.len() != outputs.len() || times.contains(&Duration::ZERO))
    {
        return Err(Error::Data(
            "archive requires images and, if timed, one positive duration per image".into(),
        ));
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = FileOptions::default().compression_method(CompressionMethod::Stored);
    let mut items = Vec::with_capacity(outputs.len());
    for (index, output) in outputs.iter().enumerate() {
        // Only the occurrence index and a built-in suffix enter a member name.
        let name = format!("images/{:06}{}", index + 1, format.suffix());
        let mut item = write_member(&mut zip, &name, output, format, sampling(index))
            .map_err(|error| error.with_prefix(&format!("archive item {} ({name})", index + 1)))?;
        if let Some(times) = durations {
            item["duration_seconds"] = seconds(times[index]).into();
        }
        items.push(item);
    }
    operation::phase(OperationPhase::Finish)?;
    zip.start_file("manifest.json", stored).map_err(zip_error)?;
    serde_json::to_writer(&mut zip, &json!({"version": 1, "items": items}))
        .map_err(|error| Error::Render(format!("archive manifest: {error}").into()))?;
    let bytes = zip.finish().map_err(zip_error)?.into_inner();
    operation::phase(OperationPhase::Write)?;
    Ok(bytes.into())
}

#[cfg(test)]
mod tests;
