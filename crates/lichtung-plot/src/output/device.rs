//! Third-party publication devices borrow a destination for a single finite job.

use std::{cell::Cell, io::Write};

use crate::{
    errors::{ErrorContext, OperationEffect, OperationFailure, OperationPhase},
    layout::{PhysicalSize, Rect, RootSize},
    operation, Error, Output, Result,
};

use super::{
    Format, PdfBookmark, PngOptions, PointFrame, PublicationItem, PublicationPage, RegionPlan,
};

/// A built-in format or a device borrowed for the duration of one call.
#[non_exhaustive]
pub enum Publication<'a> {
    /// One of the renderer's built-in byte formats.
    Format(Format),
    /// A ZIP of independent pages. For timed frames, pass
    /// [`crate::output::ArchiveOptions`] directly to [`crate::animation::Frames::save_with`].
    Archive(super::ArchiveOptions),
    /// An application-supplied device.
    Device(&'a mut dyn PublicationDevice),
}

impl From<Format> for Publication<'_> {
    fn from(format: Format) -> Self {
        Self::Format(format)
    }
}

impl From<PngOptions> for Publication<'_> {
    fn from(options: PngOptions) -> Self {
        Self::Format(options.into())
    }
}

impl<'a, D: PublicationDevice> From<&'a mut D> for Publication<'a> {
    fn from(device: &'a mut D) -> Self {
        Self::Device(device)
    }
}

impl<'a> From<&'a mut (dyn PublicationDevice + '_)> for Publication<'a> {
    fn from(device: &'a mut (dyn PublicationDevice + '_)) -> Self {
        Self::Device(device)
    }
}

/// The destination borrowed by a single session. A native device already
/// holds its host surface and is never given an unrelated writer.
pub enum DeviceTarget<'a> {
    /// Write the complete artifact to this stream, without flushing or closing it.
    Writer(&'a mut dyn Write),
    /// Draw on the surface bound by the application.
    Native(NativeTarget<'a>),
}

/// A borrowed native destination. By default the host may be affected as
/// soon as the session begins. A recording device can defer that boundary.
pub struct NativeTarget<'a>(&'a Cell<bool>);

impl<'a> NativeTarget<'a> {
    /// For devices that initially draw only to private storage. Call the
    /// returned function immediately *before* touching the host, including
    /// any operation that could fail after changing its state.
    pub fn defer(self) -> impl FnOnce() + 'a {
        self.0.set(false);
        move || self.0.set(true)
    }
}

impl<'a> DeviceTarget<'a> {
    /// Take the job's writer, rejecting a native-surface job.
    pub fn into_writer(self) -> Result<&'a mut dyn Write> {
        match self {
            Self::Writer(writer) => Ok(writer),
            Self::Native(_) => Err(Error::Data("native surface has no byte stream".into())),
        }
    }
}

/// An ordered finite job. The same page can occur more than once.
pub struct PublicationJob<'a> {
    pages: &'a [PublicationPage],
    bookmarks: &'a [PdfBookmark],
}

impl PublicationJob<'_> {
    /// Inspect the requested outline before committing to the job.
    pub const fn bookmarks(&self) -> &[PdfBookmark] {
        self.bookmarks
    }

    /// Inspect every prepared occurrence in publication order.
    pub fn pages(&self) -> impl ExactSizeIterator<Item = &PublicationPage> {
        self.pages.iter()
    }

    /// Inspect the same occurrence geometry as `begin_page` before writing.
    pub fn page_info(&self) -> impl ExactSizeIterator<Item = PageInfo> + '_ {
        self.pages
            .iter()
            .enumerate()
            .map(|(index, page)| PageInfo::new(index, page))
    }
}

/// Whole-job information available before the first page begins.
#[derive(Debug, Clone, Copy)]
pub struct JobInfo<'a> {
    bookmarks: &'a [PdfBookmark],
    page_count: usize,
}

impl JobInfo<'_> {
    /// Unicode outline and zero-based destinations to deliver with this job.
    pub const fn bookmarks(&self) -> &[PdfBookmark] {
        self.bookmarks
    }

    /// Number of actual page occurrences.
    pub const fn page_count(&self) -> usize {
        self.page_count
    }
}

/// Geometry and identity of one occurrence in a device job.
#[derive(Debug, Clone, Copy)]
pub struct PageInfo {
    index: usize,
    size: (f64, f64),
    physical: Option<PhysicalSize>,
}

impl PageInfo {
    fn new(index: usize, page: &PublicationPage) -> Self {
        Self {
            index,
            size: page.size_css_px(),
            physical: page.physical_size(),
        }
    }

    /// Resolve the full sheet, root transform and content clip for a print
    /// device. Check the target's numeric and paper limits in `PublicationDevice::check`.
    pub fn point_frame(&self) -> Result<PointFrame> {
        let (width, height) = self.size;
        let viewport = Rect::new(0., 0., width, height)?;
        let size = match self.physical {
            Some(request) => {
                RootSize::with_unit(request.width(), request.height(), request.unit())?
            }
            None => RootSize::css(width, height),
        };
        RegionPlan {
            selected: viewport,
            viewport,
            size,
            padding: [0.; 4],
        }
        .point_frame()
    }

    /// Zero-based position in the job, including repeats.
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Width and height of this page's delivered frame, in CSS pixels.
    pub const fn size_css_px(&self) -> (f64, f64) {
        self.size
    }
}

/// An application-owned device. No thread transfer or global registration
/// is required. A session may borrow both the device and its destination.
pub trait PublicationDevice {
    /// Declare what can be delivered before any page is drawn.
    fn capabilities(&self) -> DeviceCapabilities;

    /// Check constraints such as paper dimensions across the whole job.
    /// This is called after the capability checks, before the first write.
    fn check(&self, _job: &PublicationJob<'_>) -> Result<()> {
        Ok(())
    }

    /// Start one job. On failure here the device cleans up its own resources.
    fn begin<'a>(
        &'a mut self,
        target: DeviceTarget<'a>,
        job: &JobInfo,
    ) -> Result<Box<dyn DeviceSession + 'a>>;
}

/// An active publication job. A failing stage stops normal dispatch; the
/// renderer calls `abort` once and never retries a write or a page.
pub trait DeviceSession {
    /// Start one occurrence, retaining its own frame.
    fn begin_page(&mut self, page: &PageInfo) -> Result<()>;
    /// Draw the next ordered batch. Graphics state can span batches.
    fn draw_items(&mut self, items: &[PublicationItem<'_>]) -> Result<()>;
    /// Commit the active page.
    fn end_page(&mut self) -> Result<()>;
    /// Complete the document including any buffered indexes or trailers.
    fn finish(&mut self) -> Result<()>;
    /// Release resources on failure without completing a page or document.
    fn abort(&mut self) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct ByteFormat {
    suffix: String,
    mime_type: String,
}

/// The target, page count and actual drawing vocabulary supported by a device.
/// A device accepting the full set may impose extra constraints in `check`.
#[must_use]
#[derive(Debug, Clone)]
pub struct DeviceCapabilities {
    bytes: Option<ByteFormat>,
    multiple: bool,
    bookmarks: bool,
    polygons: Option<Vec<[u8; 3]>>,
}

impl DeviceCapabilities {
    /// Encode a single page. Supply a dotted filename suffix and media type.
    pub fn byte_page(suffix: impl Into<String>, mime_type: impl Into<String>) -> Self {
        Self {
            bytes: Some(ByteFormat {
                suffix: suffix.into(),
                mime_type: mime_type.into(),
            }),
            ..Self::native_page()
        }
    }

    /// Encode an ordered document in a single stream.
    pub fn byte_pages(suffix: impl Into<String>, mime_type: impl Into<String>) -> Self {
        Self {
            multiple: true,
            ..Self::byte_page(suffix, mime_type)
        }
    }

    /// Access one host-owned current page.
    pub const fn native_page() -> Self {
        Self {
            bytes: None,
            multiple: false,
            bookmarks: false,
            polygons: None,
        }
    }

    /// Access a host document capable of advancing to further pages.
    pub fn native_pages() -> Self {
        Self {
            multiple: true,
            ..Self::native_page()
        }
    }

    /// Declare support for ordered Unicode titles and page destinations.
    /// Disabled by default; this does not enable multiple pages.
    pub const fn bookmarks(mut self, enabled: bool) -> Self {
        self.bookmarks = enabled;
        self
    }

    /// Whether this device can publish a document outline.
    pub const fn supports_bookmarks(&self) -> bool {
        self.bookmarks
    }

    /// Restrict dispatch to move/line/close fills in the given opaque sRGB
    /// colors, with either nonzero or even-odd filling.
    pub fn polygon_fills(mut self, colors: impl IntoIterator<Item = [u8; 3]>) -> Self {
        self.polygons = Some(colors.into_iter().collect());
        self
    }

    /// Conventional filename suffix, absent for native surfaces.
    pub fn suffix(&self) -> Option<&str> {
        self.bytes.as_ref().map(|format| format.suffix.as_str())
    }

    /// Media type, absent for native surfaces.
    pub fn mime_type(&self) -> Option<&str> {
        self.bytes.as_ref().map(|format| format.mime_type.as_str())
    }

    /// Whether this device accepts more than one page.
    pub const fn supports_multiple_pages(&self) -> bool {
        self.multiple
    }

    fn check_target(&self, native: bool, count: usize) -> Result<()> {
        if native != self.bytes.is_none() {
            return Err(Error::Data(
                "publication device and destination do not match".into(),
            ));
        }
        if count == 0 || (!self.multiple && count != 1) {
            return Err(Error::Data(
                format!("device does not accept {count} pages").into(),
            ));
        }
        if let Some(format) = &self.bytes {
            let valid = format.suffix.strip_prefix('.').is_some_and(|rest| {
                rest.split('.').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'_'))
                })
            });
            if !valid
                || !format.mime_type.split_once('/').is_some_and(|(a, b)| {
                    !a.is_empty()
                        && !b.is_empty()
                        && !b.contains('/')
                        && format.mime_type.bytes().all(|v| v.is_ascii_graphic())
                })
            {
                return Err(Error::Data(
                    "device requires a dotted suffix and a media type".into(),
                ));
            }
        }
        Ok(())
    }
}

impl DeviceCapabilities {
    fn check_page(&self, page: &PublicationPage, index: usize) -> Result<()> {
        use super::PathVerb;
        let Some(colors) = &self.polygons else {
            return Ok(());
        };
        for (position, item) in page.items().enumerate() {
            operation::checkpoint()?;
            let layer = match &item {
                PublicationItem::Fill { layer, .. }
                | PublicationItem::Image { layer, .. }
                | PublicationItem::Stroke { layer, .. }
                | PublicationItem::GlyphRun { layer, .. } => *layer,
                _ => None,
            };
            let reason = match item {
                PublicationItem::Fill { path, paint, .. } => {
                    if !paint
                        .opaque_srgb8()
                        .is_some_and(|rgb| colors.contains(&rgb))
                    {
                        "unsupported fill color or opacity"
                    } else if path.verbs().all(|verb| {
                        matches!(
                            verb,
                            PathVerb::MoveTo(..) | PathVerb::LineTo(..) | PathVerb::Close
                        )
                    }) {
                        continue;
                    } else {
                        "curved path"
                    }
                }
                PublicationItem::Image { .. } => "image",
                PublicationItem::Stroke { .. } => "stroke",
                PublicationItem::GlyphRun { .. } => "text",
                _ => "non-polygon drawing operation",
            };
            return Err(Error::Render(
                format!(
                    "{} polygon device: page {}, item {}{}: {reason}",
                    self.mime_type().unwrap_or("native"),
                    index + 1,
                    position + 1,
                    layer.map_or_else(String::new, |name| format!(" in layer {name:?}"))
                )
                .into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) enum Job<'a> {
    Single(&'a Output),
    Document(&'a [Output], &'a [PdfBookmark]),
}

/// Resolve the actual pages and validate the entire job before handing the
/// destination to a device. Validation borrows the exact pages it will draw.
struct Prepared<'a> {
    pages: Vec<PublicationPage>,
    bookmarks: &'a [PdfBookmark],
    capabilities: DeviceCapabilities,
}

impl<'a> Prepared<'a> {
    fn new(device: &dyn PublicationDevice, outputs: Job<'a>, native: bool) -> Result<Self> {
        operation::phase(OperationPhase::Check)?;
        let capabilities = operation::external(|| device.capabilities());
        let (outputs, bookmarks) = match outputs {
            Job::Single(output) => (std::slice::from_ref(output), &[][..]),
            Job::Document(_, marks) if !marks.is_empty() && !capabilities.bookmarks => {
                return Err(Error::Data(
                    format!(
                        "{} device does not support bookmarks",
                        capabilities.mime_type().unwrap_or("native")
                    )
                    .into(),
                ))
            }
            Job::Document(..) if !capabilities.multiple => {
                return Err(Error::Data(
                    "a page collection requires a document device".into(),
                ))
            }
            Job::Document(outputs, marks) => (outputs, marks),
        };
        capabilities.check_target(native, outputs.len())?;
        let mut pages = Vec::with_capacity(outputs.len());
        for (index, output) in outputs.iter().enumerate() {
            operation::checkpoint()?;
            let page = output
                .publication_page()
                .map_err(|e| e.with_prefix(&format!("page {}", index + 1)))?;
            capabilities.check_page(&page, index)?;
            pages.push(page);
        }
        operation::phase(OperationPhase::Check)?;
        operation::external(|| {
            device.check(&PublicationJob {
                pages: &pages,
                bookmarks,
            })
        })?;
        Ok(Self {
            pages,
            bookmarks,
            capabilities,
        })
    }

    fn send<'d>(
        &self,
        device: &'d mut dyn PublicationDevice,
        target: DeviceTarget<'d>,
        cleanup: &mut Option<Error>,
    ) -> Result<()> {
        let mut progress = Progress::default();
        let host = match &target {
            DeviceTarget::Writer(_) => None,
            DeviceTarget::Native(native) => Some(native.0),
        };
        let info = JobInfo {
            bookmarks: self.bookmarks,
            page_count: self.pages.len(),
        };
        operation::phase(OperationPhase::Begin)?;
        let mut session = operation::external(|| device.begin(target, &info))
            .map_err(|cause| progress.failure(host.is_some_and(Cell::get), cause))?;
        let result = progress.draw(&mut *session, &self.pages);
        if result.is_err() {
            *cleanup = operation::external(|| session.abort()).err();
        }
        operation::external(|| drop(session));
        result.map_err(|cause| progress.failure(host.is_some_and(Cell::get), cause))
    }
}

// Preserve the original cause and any actual stream effect when abort fails.
fn with_cleanup(publish: impl FnOnce(&mut Option<Error>) -> Result<()>) -> Result<()> {
    let mut cleanup = None;
    let result = publish(&mut cleanup);
    match (result, cleanup) {
        (Err(cause), Some(secondary)) => {
            let mut report = match cause {
                Error::Operation(report) => report,
                cause => {
                    let phase = operation::current_phase().expect("active publication");
                    Box::new(OperationFailure::new(
                        phase,
                        ErrorContext::new().with_operation(phase),
                        OperationEffect::Unchanged,
                        cause,
                    ))
                }
            };
            report.record_cleanup(secondary);
            Err(Error::Operation(report))
        }
        (result, _) => result,
    }
}

#[derive(Default)]
struct Progress {
    completed: usize,
    active: Option<usize>,
}

impl Progress {
    fn draw(&mut self, session: &mut dyn DeviceSession, pages: &[PublicationPage]) -> Result<()> {
        for (index, page) in pages.iter().enumerate() {
            let info = PageInfo::new(index, page);
            operation::phase(OperationPhase::Begin)?;
            self.active = Some(index);
            operation::external(|| session.begin_page(&info))?;
            operation::phase(OperationPhase::Write)?;
            let mut items = page.items();
            let mut batch = Vec::with_capacity(items.len().min(256));
            loop {
                batch.clear();
                batch.extend(items.by_ref().take(256));
                operation::external(|| session.draw_items(&batch))?;
                if items.len() == 0 {
                    break;
                }
                operation::checkpoint()?;
            }
            operation::phase(OperationPhase::EndPage)?;
            operation::external(|| session.end_page())?;
            self.completed += 1;
            self.active = None;
        }
        operation::phase(OperationPhase::Finish)?;
        operation::external(|| session.finish())
    }

    fn failure(&self, native: bool, cause: Error) -> Error {
        if !native {
            return cause;
        }
        let phase = operation::current_phase().expect("device operation is active");
        Error::Operation(Box::new(OperationFailure::new(
            phase,
            ErrorContext::new().with_operation(phase),
            OperationEffect::DevicePartial {
                completed_pages: self.completed,
                active_page: self.active,
            },
            cause,
        )))
    }
}

pub(super) fn encoded(
    device: &mut dyn PublicationDevice,
    outputs: Job<'_>,
) -> Result<(std::sync::Arc<[u8]>, String)> {
    let job = Prepared::new(device, outputs, false)?;
    let mut bytes = Vec::new();
    with_cleanup(|cleanup| job.send(device, DeviceTarget::Writer(&mut bytes), cleanup))?;
    Ok((
        bytes.into(),
        job.capabilities
            .bytes
            .expect("validated byte device")
            .suffix,
    ))
}

pub(super) fn write(
    device: &mut dyn PublicationDevice,
    outputs: Job<'_>,
    writer: &mut dyn Write,
) -> Result<()> {
    let job = Prepared::new(device, outputs, false)?;
    with_cleanup(|cleanup| {
        super::publication::with_stream(writer, |writer| {
            job.send(device, DeviceTarget::Writer(writer), cleanup)
        })
    })
}

pub(super) fn draw(device: &mut dyn PublicationDevice, outputs: Job<'_>) -> Result<()> {
    let job = Prepared::new(device, outputs, true)?;
    let contacted = Cell::new(true);
    with_cleanup(|cleanup| {
        job.send(
            device,
            DeviceTarget::Native(NativeTarget(&contacted)),
            cleanup,
        )
    })
}
