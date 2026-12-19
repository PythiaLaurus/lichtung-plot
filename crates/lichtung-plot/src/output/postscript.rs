//! PostScript Level 3. Use the native page's CSS coordinates throughout,
//! including the support and sampling of local transparency groups.
mod mixed;
mod patterns;
mod plan;
mod writer;

use std::{fmt::Write, sync::Arc};

use super::{format::Encoding, Format, PointFrame, PrintText, RegionPlan};
use crate::{operation, Color, Error, Output, Result};
use plan::{Mark, Source};
use writer::Stream;

pub(super) fn encode(outputs: &[Output], format: &Format) -> Result<Arc<[u8]>> {
    let eps = format.encoding == Encoding::Eps;
    let device = if eps { "EPS" } else { "PS" };
    let mut sheets = Vec::new();
    let mut width = 0_f64;
    let mut height = 0_f64;
    for (i, output) in outputs.iter().enumerate() {
        operation::checkpoint()?;
        let (plan, frame) = sheet(output, format)
            .map_err(|e| e.with_prefix(&format!("{device} page {}", i + 1)))?;
        width = width.max(frame.page_box[2]);
        height = height.max(frame.page_box[3]);
        sheets.push((output, plan, frame));
    }
    let mut ps = Stream::default();
    let suffix = if eps { " EPSF-3.0" } else { "" };
    writeln!(ps.0, "%!PS-Adobe-3.0{suffix}").unwrap();
    writeln!(
        ps.0,
        "%%BoundingBox: 0 0 {} {}",
        width.ceil(),
        height.ceil()
    )
    .unwrap();
    writeln!(ps.0, "%%HiResBoundingBox: 0 0 {width} {height}").unwrap();
    writeln!(
        ps.0,
        "%%LanguageLevel: 3\n%%Pages: {}\n%%EndComments",
        sheets.len()
    )
    .unwrap();
    for (i, (output, plan, frame)) in sheets.into_iter().enumerate() {
        let n = i + 1;
        let [_, _, w, h] = frame.page_box;
        writeln!(
            ps.0,
            "%%Page: {n} {n}\n%%PageBoundingBox: 0 0 {} {}",
            w.ceil(),
            h.ceil()
        )
        .unwrap();
        if !eps {
            writeln!(
                ps.0,
                "%%BeginPageSetup\n<< /PageSize [{w} {h}] >> setpagedevice\n%%EndPageSetup"
            )
            .unwrap();
        }
        ps.0.push_str("save gsave\n");
        ps.page(output, plan, frame, format)
            .map_err(|e| e.with_prefix(&format!("{device} page {n}")))?;
        ps.0.push_str("grestore restore\nshowpage\n");
    }
    ps.0.push_str("%%Trailer\n%%EOF\n");
    Ok(ps.0.into_bytes().into())
}

fn sheet(output: &Output, format: &Format) -> Result<(RegionPlan, PointFrame)> {
    let plan = format.region.resolve(output.scene())?;
    let frame = plan.point_frame()?;
    let [_, _, w, h] = frame.page_box;
    if [w, h]
        .iter()
        .any(|&v| !(f64::from(f32::MIN_POSITIVE)..=f64::from(i32::MAX)).contains(&v))
    {
        return Err(Error::Render("unrepresentable PostScript sheet".into()));
    }
    Ok((plan, frame))
}

impl Stream {
    fn page(
        &mut self,
        output: &Output,
        plan: RegionPlan,
        frame: PointFrame,
        format: &Format,
    ) -> Result<()> {
        let [_, _, width, height] = frame.page_box;
        if let Some(matte) = format.matte {
            self.color(matte.into());
            writeln!(self.0, "0 0 {width} {height} rectfill").unwrap();
        }
        if !format.transparent && plan.padding.iter().any(|&v| v > 0.) {
            if let Some(paper) = output.scene().root_paper().filter(|c| c.get_alpha() > 0.) {
                self.color(padding(paper, format)?);
                let [left, right, top, bottom] = plan.padding.map(|n| n * 0.75);
                let inner = height - top - bottom;
                writeln!(self.0, "0 0 {width} {bottom} rectfill").unwrap();
                writeln!(self.0, "0 {} {width} {top} rectfill", height - top).unwrap();
                writeln!(self.0, "0 {bottom} {left} {inner} rectfill").unwrap();
                writeln!(
                    self.0,
                    "{} {bottom} {right} {inner} rectfill",
                    width - right
                )
                .unwrap();
            }
        }
        if let Some(clip) = frame.clip_css_px {
            if format.local_dpi().is_none() {
                super::page::validate_vector(output, plan, format.encoding)?;
            }
            let page = output.device_page(format.transparent)?;
            self.concat(frame.css_to_pt)?;
            writeln!(
                self.0,
                "{} {} {} {} rectclip",
                clip.left(),
                clip.top(),
                clip.width(),
                clip.height()
            )
            .unwrap();
            let marks = plan::prepare(
                page.items(),
                clip,
                format,
                crate::coordinates::Affine2D::identity(),
            )?;
            self.paint(&marks, format)?;
        }
        Ok(())
    }

    fn paint(&mut self, marks: &[Mark<'_>], format: &Format) -> Result<()> {
        let mut i = 0;
        while i < marks.len() {
            operation::checkpoint()?;
            let mark = &marks[i];
            if !mark.patch {
                self.vector(mark, format.print_text.unwrap_or_default(), false)?;
                i += 1;
                continue;
            }
            let mut bounds = mark.bounds;
            let mut end = i + 1;
            // Intersecting consecutive marks share one device grid and are
            // rounded only after the last source-over operation.
            while end < marks.len()
                && marks[end].patch
                && bounds.intersection(marks[end].bounds).is_some()
            {
                bounds = bounds.union(marks[end].bounds);
                end += 1;
            }
            let context = || format!("layer {}", mark.layer.unwrap_or("<unnamed>"));
            let dpi = format.local_dpi().ok_or_else(|| {
                Error::Render(
                    format!(
                        "graphics=vector_only: {} requires local compositing ({})",
                        context(),
                        mark.reason()
                    )
                    .into(),
                )
            })?;
            if format.print_text == Some(PrintText::Embedded)
                && marks[i..end].iter().any(Mark::has_text)
            {
                return Err(Error::Render(
                    format!("text=embedded: {} needs rasterized glyphs", context()).into(),
                ));
            }
            self.patch(bounds, dpi, format.matte, &marks[..i], &marks[i..end])
                .map_err(|e| e.with_prefix(&format!("{} ({})", context(), mark.reason())))?;
            i = end;
        }
        Ok(())
    }
}

fn padding(paper: Color, format: &Format) -> Result<Color> {
    let alpha = paper.get_alpha();
    if alpha >= 1. {
        return Ok(paper);
    }
    let matte = format.matte.ok_or_else(|| {
        Error::Render("translucent paper padding requires an opaque matte".into())
    })?;
    let mix = |a, b| {
        crate::render::raster::sample_byte(
            (f64::from(a) * alpha + f64::from(b) * (1. - alpha)) / 255.,
        )
    };
    Ok(Color::rgb(
        mix(paper.red(), matte.red()),
        mix(paper.green(), matte.green()),
        mix(paper.blue(), matte.blue()),
    ))
}
