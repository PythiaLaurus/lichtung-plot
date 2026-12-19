use lichtung_plot::{
    output::{
        DeviceCapabilities, DeviceSession, DeviceTarget, JobInfo, PageInfo, PathVerb,
        PublicationDevice, PublicationItem, PublicationJob,
    },
    style::FillRule,
    Error, Result,
};
use std::io::Write;

pub struct MaskPrinter {
    max_width_pt: f64,
    #[cfg(test)]
    pub checked: std::cell::Cell<usize>,
}

impl MaskPrinter {
    pub fn new(max_width_pt: f64) -> Self {
        Self {
            max_width_pt,
            #[cfg(test)]
            checked: std::cell::Cell::new(0),
        }
    }
}

struct Sheets<'a>(&'a mut dyn Write);

fn unsupported() -> Error {
    Error::Render("MaskPrinter requires an opaque black or white polygon".into())
}

impl PublicationDevice for MaskPrinter {
    fn capabilities(&self) -> DeviceCapabilities {
        DeviceCapabilities::byte_pages(".ps", "application/postscript")
            .polygon_fills([[0, 0, 0], [255, 255, 255]])
    }

    fn check(&self, job: &PublicationJob<'_>) -> Result<()> {
        #[cfg(test)]
        self.checked.set(self.checked.get() + 1);
        // Check paper and polygon operands before committing the PS header.
        for (info, page) in job.page_info().zip(job.pages()) {
            let [_, _, width, height] = info.point_frame()?.page_box;
            let number = info.index() + 1;
            if !(1.0..=self.max_width_pt).contains(&width) || !(1.0..=1440.).contains(&height) {
                return Err(Error::Render(
                    format!("page {number} exceeds printer limits").into(),
                ));
            }
            let valid = |v: f64| v == 0. || (1e-12..=32767.).contains(&v.abs());
            for item in page.items() {
                let PublicationItem::Fill { path, .. } = item else {
                    return Err(unsupported());
                };
                for verb in path.verbs() {
                    match verb {
                        PathVerb::MoveTo(x, y) | PathVerb::LineTo(x, y) if valid(x) && valid(y) => {
                        }
                        PathVerb::Close => {}
                        _ => {
                            return Err(Error::Render(
                                format!("page {number} has an unsupported polygon coordinate")
                                    .into(),
                            ))
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn begin<'a>(
        &'a mut self,
        target: DeviceTarget<'a>,
        _: &JobInfo,
    ) -> Result<Box<dyn DeviceSession + 'a>> {
        let writer = target.into_writer()?;
        writer.write_all(b"%!PS\n")?;
        Ok(Box::new(Sheets(writer)))
    }
}

impl DeviceSession for Sheets<'_> {
    fn begin_page(&mut self, page: &PageInfo) -> Result<()> {
        let frame = page.point_frame()?;
        let [_, _, width, height] = frame.page_box;
        let [a, b, c, d, tx, ty] = frame.css_to_pt;
        writeln!(self.0, "<< /PageSize [{width} {height}] >> setpagedevice")?;
        writeln!(self.0, "gsave [{a} {b} {c} {d} {tx} {ty}] concat")?;
        if let Some(clip) = frame.clip_css_px {
            writeln!(
                self.0,
                "{} {} {} {} rectclip",
                clip.left(),
                clip.top(),
                clip.width(),
                clip.height()
            )?;
        } else {
            writeln!(self.0, "0 0 0 0 rectclip")?;
        }
        Ok(())
    }

    fn draw_items(&mut self, items: &[PublicationItem<'_>]) -> Result<()> {
        for item in items {
            let PublicationItem::Fill {
                path, paint, rule, ..
            } = item
            else {
                return Err(unsupported());
            };
            let gray = match paint.opaque_srgb8() {
                Some([0, 0, 0]) => 0,
                Some([255, 255, 255]) => 1,
                _ => return Err(unsupported()),
            };
            writeln!(self.0, "{gray} setgray newpath")?;
            for verb in path.verbs() {
                match verb {
                    PathVerb::MoveTo(x, y) => writeln!(self.0, "{x} {y} moveto")?,
                    PathVerb::LineTo(x, y) => writeln!(self.0, "{x} {y} lineto")?,
                    PathVerb::Close => writeln!(self.0, "closepath")?,
                    _ => return Err(unsupported()),
                }
            }
            match rule {
                FillRule::NonZero => writeln!(self.0, "fill")?,
                FillRule::EvenOdd => writeln!(self.0, "eofill")?,
                _ => return Err(unsupported()),
            }
        }
        Ok(())
    }

    fn end_page(&mut self) -> Result<()> {
        self.0.write_all(b"grestore showpage\n")?;
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        self.0.write_all(b"%%EOF\n")?;
        Ok(())
    }
}
