use std::{borrow::Cow, collections::BTreeMap, io::Write, sync::Arc};

use crate::output::zip_writer::Package;
use zip::CompressionMethod;

use super::path::{self, BP};
use crate::{
    coordinates::Affine2D,
    layout::Rect,
    output::{format::Encoding, PublicationImage},
    render::pixel_field::encode_rgba8_png,
    Error, Result,
};

#[derive(Default)]
pub(super) struct Assets<'a>(BTreeMap<Cow<'a, [u8]>, String>);

impl<'a> Assets<'a> {
    pub(super) fn resource(
        &mut self,
        image: &'a PublicationImage,
        rect: Rect,
        transform: Affine2D,
        dpi: f64,
        encoding: Encoding,
    ) -> Result<&str> {
        if encoding != Encoding::PgfBundle {
            return Err(Error::Render(
                "image needs a separate resource; use pgf_bundle".into(),
            ));
        }
        let (data, ext) = match image.mime_type() {
            "image/png" if !image.has_pixel_field() => (Cow::Borrowed(image.as_bytes()), "png"),
            "image/jpeg" => (Cow::Borrowed(image.as_bytes()), "jpg"),
            _ => {
                let (w, h, rgba) = image.samples(rect, transform.coeffs(), dpi)?;
                let size =
                    |n| u32::try_from(n).map_err(|_| Error::Render("PGF image too large".into()));
                (
                    Cow::Owned(encode_rgba8_png(size(w)?, size(h)?, &rgba)?),
                    "png",
                )
            }
        };
        Ok(self.insert(data, ext))
    }

    pub(super) fn insert(&mut self, data: Cow<'a, [u8]>, ext: &str) -> &str {
        // Only generated names can reach either the ZIP directory or TeX.
        let id = self.0.len() + 1;
        self.0
            .entry(data)
            .or_insert_with(|| format!("resources/asset-{id}.{ext}"))
    }

    pub(super) fn archive(self, source: &[u8]) -> Result<Arc<[u8]>> {
        let mut zip = Package::new("PGF ZIP");
        zip.member("figure.pgf", source, CompressionMethod::Deflated)?;
        for (bytes, path) in self.0 {
            zip.member(&path, &bytes, CompressionMethod::Stored)?;
        }
        crate::operation::phase(crate::errors::OperationPhase::Finish)?;
        let bytes = zip.finish()?;
        crate::operation::phase(crate::errors::OperationPhase::Write)?;
        Ok(bytes)
    }
}

pub(super) fn place(src: &mut Vec<u8>, name: &str, rect: Rect, map: kurbo::Affine) -> Result<()> {
    writeln!(src, r"\begin{{pgfscope}}%")?;
    let origin = map * kurbo::Point::new(rect.left(), rect.top() + rect.height());
    let [a, b, c, d, _, _] = map.as_coeffs();
    path::matrix(src, [a / BP, b / BP, -c / BP, -d / BP], origin)?;
    let width = path::dimension(rect.width() * BP)?;
    let height = path::dimension(rect.height() * BP)?;
    writeln!(
        src,
        r"\pgftext[left,bottom]{{\includegraphics[width={width}bp,height={height}bp]{{{name}}}}}%"
    )?;
    writeln!(src, r"\end{{pgfscope}}%")?;
    Ok(())
}
