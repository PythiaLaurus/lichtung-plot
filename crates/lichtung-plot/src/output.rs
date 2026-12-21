//! Publication options.

pub(crate) mod accessibility;
pub(crate) mod audit;
pub(crate) mod delivery;
mod device;
mod format;
mod frame_format;
mod frame_html;
mod frame_publication;
pub use frame_format::{
    ApngOptions, AvifAnimationOptions, FrameFormat, GifAnimationOptions, WebpAnimationOptions,
};
pub use frame_html::{FrameHtmlOptions, VideoFormat};
mod html;
mod metafile;
mod packbits;
mod page;
mod pages;
mod pdf;
mod pgf;
mod pict;
mod pictex;
mod pixels;
mod postscript;
mod psd;
mod publication;
mod raster;
mod region;
pub(crate) mod value;
pub(crate) mod video;
mod zip_writer;

pub use crate::spec::{PngCompression, PngOptions, PngSizing};
pub use accessibility::{
    AccessibilityIssue, AccessibilityNode, AccessibilityReport, AccessibilityRole,
    AccessibilityStatistic, AccessibilitySummary,
};
pub use audit::{
    PublicationCheck, PublicationCoverage, PublicationFinding, PublicationPreset,
    PublicationReport, PublicationScaleScope, PublicationSeverity, PublicationSite,
    PublicationSpec,
};
pub use delivery::ArchiveOptions;
pub use device::{
    DeviceCapabilities, DeviceSession, DeviceTarget, JobInfo, NativeTarget, PageInfo, Publication,
    PublicationDevice, PublicationJob,
};
pub use format::{
    AvifChroma, AvifCollectionOptions, AvifOptions, BmpOptions, DocumentMetadata, EmfOptions,
    Format, GifDither, GifOptions, GifPalette, Graphics, Jp2Options, JpegOptions, MetafileText,
    PdfOptions, PgfOptions, PgfText, PictOptions, PictexMode, PictexOptions, PictexText,
    PpmOptions, PpmTransfer, PrintOptions, PrintText, PsdCompression, PsdOptions, SgiCompression,
    SgiOptions, TiffCompression, TiffOptions, WebpOptions, WmfOptions,
};
pub(crate) use page::capture::{Command, Commands};
pub use page::{
    PathVerb, PublicationFont, PublicationGlyph, PublicationImage, PublicationItem,
    PublicationPage, PublicationPaint, PublicationPath, PublicationStroke, PublicationTile,
};
pub use pages::{ItemSelector, PageSnapshot, PageSource, Pages, PdfBookmark};
pub use pdf::PdfText;
pub use pixels::{PixelBuffer, PixelFormat, PixelOptions, PixelTarget, RowOrder};
#[doc(hidden)]
pub use publication::unconfirmed_stream_write;
pub(crate) use publication::{save_inner, write_stream, Source as ImageSource};
pub(crate) use region::RegionPlan;
pub use region::{ExportRegion, PointFrame, RegionTarget};
pub use video::{
    FrameRate, MkvOptions, MovOptions, MovProfile, Mp4Options, VideoOptions, VideoTiming,
    WebmOptions,
};
