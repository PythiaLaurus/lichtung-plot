//! Explicit, call-local document properties.
use super::{ExportRegion, Format, Graphics, OpaqueColor, PdfText};
use crate::{data::Timestamp, Error, Result};

/// Author-supplied description of one document. Unset properties stay absent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentMetadata {
    /// Document title, independent of the plotted title.
    pub title: Option<String>,
    /// Author or organization.
    pub author: Option<String>,
    /// Description of the document's subject.
    pub subject: Option<String>,
    /// Keywords in the supplied order.
    pub keywords: Vec<String>,
    /// Application or workflow that created the document.
    pub creator: Option<String>,
    /// Exact creation instant. PDF stores whole seconds in UTC.
    pub creation_time: Option<Timestamp>,
}

impl DocumentMetadata {
    pub(in crate::output) fn validate(&self) -> Result<()> {
        use chrono::{DateTime, Datelike, Utc};
        if let Some(time) = &self.creation_time {
            if time.nanos() != 0
                || !DateTime::<Utc>::from_timestamp(time.seconds(), 0)
                    .is_some_and(|date| (1..=9999).contains(&date.year()))
            {
                return Err(Error::Data(
                    "PDF creation_time requires whole seconds and UTC year 0001 through 9999"
                        .into(),
                ));
            }
        }
        for (key, value) in [
            ("title", &self.title),
            ("author", &self.author),
            ("subject", &self.subject),
            ("creator", &self.creator),
        ]
        .into_iter()
        .filter_map(|(key, v)| v.as_ref().map(|text| (key, text)))
        .chain(self.keywords.iter().map(|text| ("keywords", text)))
        {
            if value.chars().any(|c| !matches!(c, '\t'|'\n'|'\r'|' '..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')) {
                return Err(Error::Data(format!("PDF metadata {key} contains a character unavailable in XML").into()));
            }
        }
        Ok(())
    }
}

macro_rules! vector_options {
    ($(#[$attr:meta])* $options:ident, $factory:ident) => {
        $(#[$attr])*
        #[must_use]
        #[derive(Clone, Debug, PartialEq)]
        pub struct $options(Format);

        impl Default for $options {
            fn default() -> Self {
                Self(Format::$factory())
            }
        }

        impl $options {
            /// Select mixed or strictly vector output.
            pub fn graphics(mut self, graphics: Graphics) -> Self {
                self.0 = self.0.graphics(graphics);
                self
            }
            /// Select the resolution of locally sampled graphics.
            pub fn raster_dpi(mut self, dpi: f64) -> Self {
                self.0 = self.0.raster_dpi(dpi);
                self
            }
            /// Select the publication frame.
            pub fn region(mut self, region: ExportRegion) -> Self {
                self.0 = self.0.region(region);
                self
            }
            /// Suppress structural paper.
            pub fn transparent(mut self, transparent: bool) -> Self {
                self.0 = self.0.transparent(transparent);
                self
            }
            /// Place an opaque background under the output.
            pub fn matte(mut self, matte: OpaqueColor) -> Self {
                self.0 = self.0.matte(matte);
                self
            }
        }

        impl From<$options> for Format {
            fn from(options: $options) -> Self {
                options.0
            }
        }

        impl From<$options> for crate::output::Publication<'_> {
            fn from(options: $options) -> Self {
                Self::Format(options.0)
            }
        }
    };
}

vector_options!(
    /// PDF settings for a single figure or a complete document.
    PdfOptions, pdf
);
vector_options!(
    /// QuickDraw PICT v2 file settings for a single figure.
    PictOptions, pict
);

impl PdfOptions {
    /// Select how the page's native text is published.
    pub fn text(mut self, text: PdfText) -> Self {
        self.0 = self.0.text(text);
        self
    }
    /// Include the logical document structure and mark the corresponding page content.
    pub fn tagged(mut self, tagged: bool) -> Self {
        self.0 = self.0.tagged(tagged);
        self
    }

    /// Attach properties to this document only.
    pub fn metadata(mut self, metadata: DocumentMetadata) -> Self {
        self.0 = self.0.metadata(metadata);
        self
    }
}

/// Text representation in PostScript or EPS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrintText {
    /// Paint positioned outlines.
    #[default]
    Outline,
    /// Print through embedded Type 3 font subsets. Requires outline embedding
    /// and subsetting permission; does not promise Unicode extraction.
    Embedded,
}

vector_options!(
    /// Settings for PostScript and EPS publication. A direct conversion uses PS.
    PrintOptions, ps
);

impl PrintOptions {
    /// Choose outlines or printable embedded fonts.
    pub fn text(mut self, text: PrintText) -> Self {
        self.0 = self.0.print_text(text);
        self
    }

    /// Select PostScript for memory, stream or file publication.
    pub fn ps(self) -> Format {
        self.0
    }

    /// Select EPS for memory, stream or file publication.
    pub fn eps(mut self) -> Format {
        self.0.encoding = super::Encoding::Eps;
        self.0
    }
}

/// Ink available in the receiving PiCTeX document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PictexMode {
    /// Black document ink on white paper.
    #[default]
    Pure,
    /// Locally scoped RGB ink. Load xcolor in the receiving document.
    ColorPackage,
}

/// How PiCTeX typesets labels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PictexText {
    /// Literal text using the document font at the original baseline and size.
    #[default]
    Document,
}

/// Settings for one or more PiCTeX environments.
///
/// Load PiCTeX (e.g. LaTeX's pictexwd) in the receiving document.
/// Labels use printable ASCII, the document font and the frozen baseline.
/// Sloped and curved outlines use narrow TeX rules; orthogonal edges retain
/// their dimensions. Images, partial opacity and complex text are rejected.
#[derive(Debug, Clone, Default, PartialEq)]
#[must_use]
pub struct PictexOptions {
    mode: PictexMode,
    text: PictexText,
    region: ExportRegion,
    transparent: bool,
    matte: Option<OpaqueColor>,
}

impl PictexOptions {
    /// Select pure PiCTeX or scoped package colors.
    pub fn mode(mut self, mode: PictexMode) -> Self {
        self.mode = mode;
        self
    }

    /// Select the text policy.
    pub fn text(mut self, text: PictexText) -> Self {
        self.text = text;
        self
    }

    /// Select the publication frame.
    pub fn region(mut self, region: ExportRegion) -> Self {
        self.region = region;
        self
    }

    /// Suppress structural paper.
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Place an opaque background under the output.
    pub fn matte(mut self, matte: OpaqueColor) -> Self {
        self.matte = Some(matte);
        self
    }
}

impl From<PictexOptions> for Format {
    fn from(options: PictexOptions) -> Self {
        Self {
            encoding: super::Encoding::Pictex(options.mode, options.text),
            transparent: options.transparent,
            matte: options.matte,
            region: options.region,
            ..Self::pictex()
        }
    }
}

impl From<PictexOptions> for crate::output::Publication<'_> {
    fn from(options: PictexOptions) -> Self {
        Self::Format(options.into())
    }
}

/// Source of text in a PGF picture.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PgfText {
    /// Paint frozen glyph outlines without requiring the author's fonts.
    #[default]
    Outline,
    /// Typeset retained runs and math fragments in the receiving document.
    /// Positions are frozen; glyphs and metrics depend on its fonts.
    Document,
}

vector_options!(
    /// Settings for one PGF picture, optionally packaged with image resources.
    PgfOptions, pgf
);

impl PgfOptions {
    /// Select frozen outlines or the paper's own fonts.
    pub fn text(mut self, text: PgfText) -> Self {
        self.0 = self.0.pgf_text(text);
        self
    }

    /// Package this picture and its resources as a ZIP.
    pub fn bundle(mut self) -> Format {
        self.0.encoding = super::Encoding::PgfBundle;
        self.0
    }
}
