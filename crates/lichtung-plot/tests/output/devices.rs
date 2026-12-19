use lichtung_plot::output::PathVerb;
use lichtung_plot::output::{
    DeviceCapabilities, DeviceSession, DeviceTarget, JobInfo, PageInfo, Pages, PublicationDevice,
    PublicationItem, PublicationJob,
};
use lichtung_plot::style::FillRule;
use lichtung_plot::{
    coordinates::Transform2D,
    elements::{Path2D, PixelData},
    errors::{OperationEffect, OperationPhase},
    Color, Element, Plot,
};
use lichtung_plot::{Error, Result};
use std::{
    cell::Cell,
    io::{self, Write},
};

#[derive(Default)]
struct MaskPrinter {
    checked: Cell<usize>,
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
        self.checked.set(self.checked.get() + 1);
        for (i, page) in job.pages().enumerate() {
            if page.size_css_px().0 > 192.0 {
                return Err(Error::Render(
                    format!("page {} exceeds 2 inches", i + 1).into(),
                ));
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
        let (width, height) = page.size_css_px();
        let (w_pt, h_pt) = (width * 0.75, height * 0.75);
        writeln!(self.0, "<< /PageSize [{w_pt} {h_pt}] >> setpagedevice")?;
        writeln!(self.0, "gsave 0 {h_pt} translate .75 -.75 scale")?;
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

fn masks() -> Result<Pages> {
    let sheet = |width: u32, path: Path2D| {
        Plot::drawing().size(width, 96).add(
            Element::path(path)
                .transform(Transform2D::figure_px())
                .fill_paint(Color::rgb(0, 0, 0))
                .no_stroke(),
        )
    };
    let a = sheet(
        96,
        Path2D::from_points([(10., 20.), (30., 20.), (30., 40.)], true)?,
    )?;
    let frame = Path2D::rect(12., 12., 168., 72.)?
        .extend_path(&Path2D::rect(36., 30., 120., 36.)?)
        .fill_rule(FillRule::EvenOdd);
    let b = sheet(192, frame)?;
    Pages::new(&[&a, &b])
}

#[test]
fn polygon_device_preflights_every_page_and_delivers_one_document() -> Result<()> {
    let mut stream = Vec::new();
    let mut printer = MaskPrinter::default();
    let book = masks()?;
    let outputs = book.render()?;
    let [a, b] = outputs.as_slice() else {
        unreachable!()
    };
    let directory = tempfile::tempdir()?;
    let target = directory.path().join("pair.ps");
    std::fs::write(&target, b"old")?;
    let pixels =
        PixelData::rgba8(2, 1, vec![10, 40, 90, 255, 110, 70, 51, 255])?.extent(0., 2., 0., 1.)?;
    let photo = Plot::drawing()
        .size(192, 96)
        .x_limits(0., 2.)
        .y_limits(0., 1.)
        .add_named(Element::image(pixels), "photo")?;
    let unsupported = Pages::new(&[a, &photo])?;
    let error = unsupported.write_to(&mut stream, &mut printer).unwrap_err();
    assert!(
        error.to_string().contains("page 2") && error.to_string().contains("image"),
        "{error}"
    );
    assert!(unsupported.save_with(&target, &mut printer).is_err());
    assert_eq!(std::fs::read(&target)?, b"old");
    assert_eq!(printer.checked.get(), 0);
    let wide = Plot::drawing().size(193, 96);
    let error = Pages::new(&[a, &wide])?
        .write_to(&mut stream, &mut printer)
        .unwrap_err();
    assert!(error.to_string().contains("page 2 exceeds"), "{error}");
    assert_eq!(printer.checked.get(), 1);
    assert!(stream.is_empty());
    let device: &mut dyn PublicationDevice = &mut printer;
    book.write_to(&mut stream, device)?;
    assert_eq!(book.encode(device)?.as_ref(), stream);
    book.save_with(directory.path().join("pair"), device)?;
    assert_eq!(std::fs::read(target)?, stream);
    let ps = std::str::from_utf8(&stream).unwrap();
    assert!(ps.starts_with("%!PS\n") && ps.ends_with("%%EOF\n"));
    assert_eq!(ps.matches("showpage").count(), 2);
    assert_eq!(ps.matches("eofill").count(), 1);
    assert!(ps.contains("10 20 moveto\n30 20 lineto\n30 40 lineto\n"));
    assert!(ps.find("[72 72]").unwrap() < ps.find("[144 72]").unwrap());
    let single = a.save_with(directory.path().join("mask"), &mut printer)?;
    assert_eq!(single.publication_page()?.size_css_px(), (96., 96.));
    assert_eq!(
        std::fs::read(directory.path().join("mask.ps"))?,
        single.encode(&mut printer)?.as_ref()
    );
    let repeated = Pages::new(&[b, a, a])?.encode(&mut printer)?;
    assert_eq!(
        std::str::from_utf8(&repeated)
            .unwrap()
            .matches("showpage")
            .count(),
        3
    );
    Ok(())
}

#[test]
fn short_writer_stops_in_second_page_header_and_the_device_can_retry() -> Result<()> {
    let book = masks()?;
    let mut printer = MaskPrinter::default();
    let full = book.encode(&mut printer)?;
    let boundary = std::str::from_utf8(&full)
        .unwrap()
        .find("[144 72]")
        .unwrap()
        + 3;
    let mut storage = vec![0; boundary];
    let Error::Operation(report) = book
        .write_to(&mut storage.as_mut_slice(), &mut printer)
        .unwrap_err()
    else {
        panic!()
    };
    assert_eq!(report.phase(), OperationPhase::Begin);
    assert_eq!(
        report.effect(),
        &OperationEffect::StreamPrefix {
            confirmed_bytes: boundary as u64,
            may_have_more: false
        }
    );
    assert!(matches!(report.cause(), Error::Io(cause) if cause.kind()==io::ErrorKind::WriteZero));
    assert_eq!(storage, full[..boundary]);
    let mut retry = Vec::new();
    book.write_to(&mut retry, &mut printer)?;
    assert_eq!(retry, full.as_ref());
    Ok(())
}

#[derive(Default)]
struct Host {
    events: Vec<&'static str>,
    current: usize,
    native: bool,
    private: bool,
    fail_finish: bool,
}
struct Session<'a> {
    host: &'a mut Host,
    stream: Option<&'a mut dyn Write>,
}

impl PublicationDevice for Host {
    fn capabilities(&self) -> DeviceCapabilities {
        if self.native {
            DeviceCapabilities::native_pages()
        } else {
            DeviceCapabilities::byte_pages(".test", "application/x-test")
        }
    }
    fn begin<'a>(
        &'a mut self,
        target: DeviceTarget<'a>,
        info: &JobInfo,
    ) -> Result<Box<dyn DeviceSession + 'a>> {
        assert_eq!(info.page_count(), 2);
        self.events.push("begin");
        let stream = match target {
            DeviceTarget::Native(native) => {
                if self.private {
                    let _commit = native.defer();
                    return Err(Error::Render("private recording".into()));
                }
                None
            }
            DeviceTarget::Writer(w) => {
                w.write_all(b"header")?;
                Some(w)
            }
        };
        Ok(Box::new(Session { host: self, stream }))
    }
}

impl DeviceSession for Session<'_> {
    fn begin_page(&mut self, info: &PageInfo) -> Result<()> {
        self.host.current = info.index();
        self.host.events.push("page");
        Ok(())
    }
    fn draw_items(&mut self, _: &[PublicationItem<'_>]) -> Result<()> {
        self.host.events.push("draw");
        if let Some(w) = &mut self.stream {
            w.write_all(b"ink")?;
        }
        if self.host.current == 1 && !self.host.fail_finish {
            return Err(io::Error::from_raw_os_error(28).into());
        }
        Ok(())
    }
    fn end_page(&mut self) -> Result<()> {
        self.host.events.push("end");
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        self.host.events.push("finish");
        Err(io::Error::from_raw_os_error(28).into())
    }
    fn abort(&mut self) -> Result<()> {
        self.host.events.push("abort");
        Err(Error::Render("cleanup".into()))
    }
}

#[test]
fn first_failure_preserves_phase_progress_and_secondary_cleanup() -> Result<()> {
    let pages = masks()?;
    let mut host = Host {
        native: true,
        ..Host::default()
    };
    let mut stream = Vec::new();
    assert!(pages.write_to(&mut stream, &mut host).is_err());
    assert!(host.events.is_empty());
    host.private = true;
    assert!(matches!(pages.draw_to(&mut host), Err(Error::Render(_))));
    assert_eq!(host.events, ["begin"]);
    host.events.clear();
    host.private = false;
    let Error::Operation(error) = pages.draw_to(&mut host).unwrap_err() else {
        panic!()
    };
    assert_eq!(error.phase(), OperationPhase::Write);
    assert_eq!(
        error.effect(),
        &OperationEffect::DevicePartial {
            completed_pages: 1,
            active_page: Some(1)
        }
    );
    assert!(matches!(error.cause(), Error::Io(e) if e.raw_os_error()==Some(28)));
    assert!(matches!(error.cleanup_error(), Some(Error::Render(_))));
    assert_eq!(
        host.events,
        ["begin", "page", "draw", "end", "page", "draw", "abort"]
    );
    host.events.clear();
    host.native = false;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("book.test");
    std::fs::write(&path, b"previous")?;
    assert!(pages.save_with(&path, &mut host).is_err());
    assert_eq!(std::fs::read(path)?, b"previous");
    host.events.clear();
    host.fail_finish = true;
    let Error::Operation(error) = pages.write_to(&mut stream, &mut host).unwrap_err() else {
        panic!()
    };
    assert_eq!(error.phase(), OperationPhase::Finish);
    assert_eq!(
        error.effect(),
        &OperationEffect::StreamPrefix {
            confirmed_bytes: 12,
            may_have_more: false
        }
    );
    assert!(matches!(error.cause(), Error::Io(e) if e.raw_os_error()==Some(28)));
    assert!(error.cleanup_error().is_some());
    assert_eq!(stream, b"headerinkink");
    assert_eq!(
        host.events,
        ["begin", "page", "draw", "end", "page", "draw", "end", "finish", "abort"]
    );
    Ok(())
}
