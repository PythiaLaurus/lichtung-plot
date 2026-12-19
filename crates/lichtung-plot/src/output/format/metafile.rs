//! Settings available on classic Windows metafiles.
use super::{Encoding, ExportRegion, Format, Graphics, OpaqueColor};

/// Text representations supported by both classic GDI writers.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MetafileText {
    /// Draw the positioned contours from the frozen face. No device font is required.
    #[default]
    Outline,
}

macro_rules! options {
    ($name:ident,$factory:ident,$docs:literal) => {
        #[doc=$docs]
        #[derive(Clone, Debug, PartialEq)]
        #[must_use]
        pub struct $name(Format);
        impl Default for $name {
            fn default() -> Self {
                Self(Format::$factory())
            }
        }
        impl $name {
            /// Select the representation of frozen glyph runs.
            pub fn text(mut self, text: MetafileText) -> Self {
                match &mut self.0.encoding {
                    Encoding::Emf(mode) | Encoding::Wmf(mode, _) => *mode = text,
                    _ => unreachable!(),
                }
                self
            }
            /// Select mixed or strictly vector output.
            pub fn graphics(mut self, graphics: Graphics) -> Self {
                self.0 = self.0.graphics(graphics);
                self
            }
            /// Set the sampling density of local mixed graphics.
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
            /// Place an opaque background under the complete picture.
            pub fn matte(mut self, matte: OpaqueColor) -> Self {
                self.0 = self.0.matte(matte);
                self
            }
        }
        impl From<$name> for Format {
            fn from(options: $name) -> Self {
                options.0
            }
        }
        impl From<$name> for crate::output::Publication<'_> {
            fn from(options: $name) -> Self {
                Self::Format(options.0)
            }
        }
    };
}
options!(
    EmfOptions,
    emf,
    "Classic EMF on a 100 logical units/mm device."
);
options!(
    WmfOptions,
    wmf,
    "Placeable WMF with signed 16-bit logical coordinates."
);
impl WmfOptions {
    /// Set a positive logical grid density (default 1440). Lower it for wide pages.
    pub fn units_per_inch(mut self, units: u16) -> Self {
        let Encoding::Wmf(_, value) = &mut self.0.encoding else {
            unreachable!()
        };
        *value = units;
        self
    }
}
