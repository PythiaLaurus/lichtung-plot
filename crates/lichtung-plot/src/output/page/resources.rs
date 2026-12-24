use std::sync::Arc;

use crate::composition::{decode_raster_rgba8, read_data_uri};
use crate::font::canonical::{FaceIdentity, FrozenFontRegistry};
use crate::render::pixel_field::FrozenPixelImage;
use crate::{Error, Result};

/// One used native face. A face identity and glyph outlines do not imply
/// permission to distribute the original font file.
#[derive(Clone)]
pub struct PublicationFont {
    pub(crate) identity: FaceIdentity,
    embedding: Option<Arc<Vec<u8>>>,
    subset: bool,
    bold: Option<bool>,
    units_per_em: Option<u16>,
}

impl PublicationFont {
    /// SHA-256 of the actual retained file.
    pub fn file_digest(&self) -> [u8; 32] {
        self.identity.sha256
    }

    /// Face index in that file.
    pub fn face_index(&self) -> u32 {
        self.identity.face_index
    }

    /// Selected `wght` design coordinate, if present. Other axes stay
    /// at their defaults in the retained file.
    pub fn weight_axis(&self) -> Option<f32> {
        self.identity.weight_axis()
    }

    /// Complete file only when all faces declare editable or installable
    /// outline embedding. The publisher must also respect the font licence.
    pub fn embedding_bytes(&self) -> Option<&[u8]> {
        self.embedding.as_deref().map(Vec::as_slice)
    }

    /// Whether the supplied resource permits embedding a subset of this face.
    pub fn allows_subsetting(&self) -> bool {
        self.subset
    }

    pub(in crate::output) const fn is_bold(&self) -> Option<bool> {
        self.bold
    }

    pub(in crate::output) const fn units_per_em(&self) -> Option<u16> {
        self.units_per_em
    }

    pub(in crate::output) fn new(
        fonts: &FrozenFontRegistry,
        identity: FaceIdentity,
    ) -> Result<Self> {
        let bytes = fonts
            .retained_file(identity)
            .ok_or_else(|| Error::Render("missing publication face".into()))?;
        let (bold, units_per_em) = ttf_parser::Face::parse(bytes, identity.face_index)
            .ok()
            .map_or((None, None), |face| {
                (Some(identity.is_bold(&face)), Some(face.units_per_em()))
            });
        let faces = ttf_parser::fonts_in_collection(bytes).unwrap_or(1);
        let mut subset = false;
        for i in 0..faces {
            crate::operation::check()?;
            let Ok(face) = ttf_parser::Face::parse(bytes, i) else {
                return Ok(Self::outlines_only(identity, bold, units_per_em));
            };
            if !face.is_outline_embedding_allowed()
                || !matches!(
                    face.permissions(),
                    Some(ttf_parser::Permissions::Installable | ttf_parser::Permissions::Editable)
                )
            {
                return Ok(Self::outlines_only(identity, bold, units_per_em));
            }
            if i == identity.face_index {
                subset = face.is_subsetting_allowed();
            }
        }
        Ok(Self {
            identity,
            embedding: Some(Arc::clone(bytes)),
            subset,
            bold,
            units_per_em,
        })
    }

    fn outlines_only(
        identity: FaceIdentity,
        bold: Option<bool>,
        units_per_em: Option<u16>,
    ) -> Self {
        Self {
            identity,
            embedding: None,
            subset: false,
            bold,
            units_per_em,
        }
    }
}

impl std::fmt::Debug for PublicationFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicationFont")
            .field("face", &self.identity)
            .field("embeddable", &self.embedding.is_some())
            .finish_non_exhaustive()
    }
}

/// Sealed image resource. Encoded bytes preserve the original colour metadata.
/// A deferred pixel field additionally supports direct device-scale sampling.
#[derive(Clone)]
pub struct PublicationImage(Arc<Image>);

struct Image {
    owner: Option<Arc<crate::composition::AssetOwner>>,
    mime: String,
    bytes: Vec<u8>,
    field: Option<Arc<FrozenPixelImage>>,
    viewer_fonts: bool,
}

impl PublicationImage {
    pub(super) fn owner(&self) -> Option<&crate::composition::AssetOwner> {
        self.0.owner.as_deref()
    }

    /// Media type of the encoded bytes, including `image/svg+xml` for
    /// externally authored vector graphics.
    pub fn mime_type(&self) -> &str {
        &self.0.mime
    }

    /// Sealed file data. For a deferred field this is its portable rendition.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0.bytes
    }

    /// The external SVG could only be retained in viewer-font form.
    pub fn requires_viewer_fonts(&self) -> bool {
        self.0.viewer_fonts
    }

    // Resources are sealed before page capture. For a placement's effective
    // resolution, read the frame dimensions without allocating sample buffers.
    pub(in crate::output) fn raster_dimensions(&self) -> Option<(u32, u32)> {
        use std::io::Cursor;
        let bytes = Cursor::new(self.as_bytes());
        let dimensions = match self.mime_type() {
            "image/png" => png::Decoder::new(bytes).read_header_info().ok()?.size(),
            "image/jpeg" | "image/jpg" => {
                let mut decoder = zune_jpeg::JpegDecoder::new(bytes);
                decoder.decode_headers().ok()?;
                let (width, height) = decoder.dimensions()?;
                (width.try_into().ok()?, height.try_into().ok()?)
            }
            "image/webp" => image_webp::WebPDecoder::new(bytes).ok()?.dimensions(),
            "image/gif" => {
                let reader = gif::DecodeOptions::new().read_info(bytes).ok()?;
                (reader.width().into(), reader.height().into())
            }
            _ => return None,
        };
        (dimensions.0 != 0 && dimensions.1 != 0).then_some(dimensions)
    }

    /// Decode a raster resource according to the core colour policy. Returns
    /// width, height and row-major straight-alpha sRGB bytes.
    pub fn decode_srgba8(&self) -> Result<(usize, usize, Vec<u8>)> {
        decode_raster_rgba8(self.0.mime.trim_start_matches("image/"), &self.0.bytes)
    }

    pub(in crate::output) fn field(&self) -> Option<&FrozenPixelImage> {
        self.0.field.as_deref()
    }

    /// Whether to use `sample_local` for single-stage device sampling.
    pub fn has_pixel_field(&self) -> bool {
        self.0.field.is_some()
    }

    /// For a frozen field, return premultiplied sRGB at an image-local CSS
    /// point relative to its top left. The footprint is the inverse device
    /// Jacobian `[dx/dX, dx/dY, dy/dX, dy/dY]`. Ordinary images return `None`.
    pub fn sample_local(&self, point: (f64, f64), footprint: [f64; 4]) -> Result<Option<[f64; 4]>> {
        let Some(field) = &self.0.field else {
            return Ok(None);
        };
        if !point.0.is_finite() || !point.1.is_finite() || footprint.iter().any(|f| !f.is_finite())
        {
            return Err(Error::Data("non-finite publication image sample".into()));
        }
        let [a, b, c, d] = footprint;
        field.sample_local(point.0, point.1, a, b, c, d).map(Some)
    }
}

impl std::fmt::Debug for PublicationImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicationImage")
            .field("mime", &self.mime_type())
            .field("bytes", &self.as_bytes().len())
            .finish_non_exhaustive()
    }
}

impl super::build::Builder {
    pub(super) fn resource(
        &mut self,
        view: &crate::composition::AssetView,
        field: Option<&Arc<FrozenPixelImage>>,
    ) -> Result<PublicationImage> {
        // Vector preflight follows the sealed input document, before any
        // device-local outline conversion could discard a source reference.
        let (uri, viewer_fonts, owner) = if self.source_assets {
            (view.preserved.as_ref(), false, view.owner.clone())
        } else {
            let (uri, viewer_fonts) = view.publication_resource()?;
            (uri, viewer_fonts, None)
        };
        let (mime, bytes) = read_data_uri(uri)?;
        if let Some(existing) = self.images.iter().find(|image| {
            image.0.owner == owner
                && image.0.mime == mime
                && image.0.viewer_fonts == viewer_fonts
                && match (&image.0.field, field) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                }
                && image.0.bytes == bytes
        }) {
            return Ok(existing.clone());
        }
        let image = PublicationImage(Arc::new(Image {
            owner,
            mime,
            bytes,
            field: field.cloned(),
            viewer_fonts,
        }));
        self.images.push(image.clone());
        Ok(image)
    }
}

impl PublicationImage {
    // The sampled resource covers only this mark. Its final local axes
    // determine density; the surrounding page and supplied photos stay intact.
    pub(in crate::output) fn samples(
        &self,
        rect: crate::layout::Rect,
        transform: [f64; 6],
        dpi: f64,
    ) -> Result<(usize, usize, Vec<u8>)> {
        use resvg::tiny_skia::{IntSize, Pixmap, Transform};

        if !self.has_pixel_field() && self.mime_type() != "image/svg+xml" {
            return self.decode_srgba8();
        }
        let [a, b, c, d, _, _] = transform;
        let size =
            crate::layout::RootSize::css(rect.width() * a.hypot(b), rect.height() * c.hypot(d));
        let (width, height) = size.raster_dimensions(crate::output::PngSizing::Dpi(dpi))?;
        let (cols, rows) = (width.max(1) as usize, height.max(1) as usize);
        if let Some(field) = self.field() {
            let (_, _, data) = field.bake_rgba8(cols, rows, rect.width(), rect.height())?;
            return Ok((cols, rows, data));
        }
        if self.requires_viewer_fonts() {
            return Err(Error::Render(
                "Image sampling requires outlined text in sealed SVG assets".into(),
            ));
        }
        let tree = crate::composition::raster_svg(self.as_bytes())?;
        let (width, height, rgba) = crate::render::pixel_field::allocate_rgba8_buffer(cols, rows)?;
        let target = IntSize::from_wh(width, height)
            .ok_or_else(|| Error::Render("invalid image dimensions".into()))?;
        let mut pixmap = Pixmap::from_vec(rgba, target)
            .ok_or_else(|| Error::Render("invalid image storage".into()))?;
        let source = tree.size();
        let scale = Transform::from_scale(
            target.to_size().width() / source.width(),
            target.to_size().height() / source.height(),
        );
        if !scale.is_valid() {
            return Err(Error::Render("unrepresentable image transform".into()));
        }
        crate::operation::checkpoint()?;
        resvg::render(&tree, scale, &mut pixmap.as_mut());
        crate::operation::checkpoint()?;
        Ok((cols, rows, pixmap.take_demultiplied()))
    }
}
