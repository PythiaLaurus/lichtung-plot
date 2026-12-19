//! MS-EMF in MM_TEXT on a virtual 100 dots/mm reference device.
use super::{color, coordinate, failure, rectangular, sdk, winding, ClipPath, Device, Dib};
use crate::{
    operation,
    output::PublicationStroke,
    style::{FillRule, LineCap, LineJoin},
    Result,
};
use emfsdk::{
    emf::{
        BitmapSourceBounds, EmfHeader, EmfHeaderExtension1, EmfHeaderExtension2, EmfMetafile,
        EmfRecord, EmfRecordData as Record, EmrBitmapBuffer, EmrCreateBrushIndirect,
        EmrDeleteObject, EmrEof, EmrExtCreatePen, EmrFillPath, EmrIntersectClipRect, EmrLineTo,
        EmrMoveToEx, EmrPolyPointsL, EmrRestoreDc, EmrSelectClipPath, EmrSelectObject,
        EmrSetBkMode, EmrSetMapMode, EmrSetMiterLimit, EmrSetPolyFillMode, EmrSetStretchBltMode,
        EmrStretchDiBits, EmrStrokePath,
    },
    types::{PointL, RectL, SizeL},
    SdkWrite, Writer,
};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};

const SCALE: f64 = 2540. / 96.;
const NULL_BRUSH: u32 = 0x8000_0005;
const NULL_PEN: u32 = 0x8000_0008;

pub(super) struct Emf {
    frame: RectL,
    records: Vec<EmfRecord>,
}

fn point(p: Point) -> Result<PointL> {
    Ok(PointL {
        x: coordinate(p.x * SCALE)?,
        y: coordinate(p.y * SCALE)?,
    })
}
fn rect(b: Rect) -> Result<RectL> {
    Ok(RectL {
        left: coordinate(b.x0 * SCALE)?,
        top: coordinate(b.y0 * SCALE)?,
        right: coordinate(b.x1 * SCALE)?,
        bottom: coordinate(b.y1 * SCALE)?,
    })
}

impl Emf {
    pub(super) fn new(size: (f64, f64)) -> Result<Self> {
        let frame = rect(Rect::from_origin_size(Point::ORIGIN, size))?;
        if frame.right <= 0 || frame.bottom <= 0 {
            return Err(failure("page is smaller than the EMF physical grid"));
        }
        let mut this = Self {
            frame,
            records: Vec::new(),
        };
        this.push(&Record::SetMapMode(EmrSetMapMode { map_mode: 1 }))?;
        this.push(&Record::SetBkMode(EmrSetBkMode { background_mode: 1 }))?;
        this.push(&Record::SetStretchBltMode(EmrSetStretchBltMode {
            stretch_mode: 3,
        }))?;
        this.select(NULL_BRUSH)?;
        this.select(NULL_PEN)?;
        Ok(this)
    }

    fn push(&mut self, data: &Record<'_>) -> Result<()> {
        self.records.push(data.to_record().map_err(sdk)?);
        Ok(())
    }
    fn select(&mut self, object_index: u32) -> Result<()> {
        self.push(&Record::SelectObject(EmrSelectObject { object_index }))
    }
    // Only handle 1 is ever live. Deselect it before deletion, including
    // across SaveDC boundaries, so the handle count is independent of scene size.
    fn release(&mut self, stock: u32) -> Result<()> {
        self.select(stock)?;
        self.push(&Record::DeleteObject(EmrDeleteObject { object_index: 1 }))
    }
    fn rule(&mut self, rule: FillRule) -> Result<()> {
        self.push(&Record::SetPolyFillMode(EmrSetPolyFillMode {
            polygon_fill_mode: u32::from(winding(rule)),
        }))
    }

    fn path(&mut self, path: &BezPath, bounds: RectL) -> Result<()> {
        self.push(&Record::BeginPath)?;
        let mut previous = Point::ORIGIN;
        let mut start = Point::ORIGIN;
        for element in path.iter() {
            operation::check()?;
            previous = match element {
                PathEl::MoveTo(p) => {
                    self.push(&Record::MoveToEx(EmrMoveToEx { point: point(p)? }))?;
                    start = p;
                    p
                }
                PathEl::LineTo(p) => {
                    self.push(&Record::LineTo(EmrLineTo { point: point(p)? }))?;
                    p
                }
                PathEl::QuadTo(control, end) => {
                    let first = previous.lerp(control, 2. / 3.);
                    let second = end.lerp(control, 2. / 3.);
                    self.cubic(bounds, first, second, end)?;
                    end
                }
                PathEl::CurveTo(first, second, end) => {
                    self.cubic(bounds, first, second, end)?;
                    end
                }
                PathEl::ClosePath => {
                    self.push(&Record::CloseFigure)?;
                    start
                }
            };
        }
        self.push(&Record::EndPath)
    }
    fn cubic(&mut self, bounds: RectL, first: Point, second: Point, end: Point) -> Result<()> {
        self.push(&Record::PolyBezierTo(EmrPolyPointsL {
            bounds,
            points: vec![point(first)?, point(second)?, point(end)?],
        }))
    }

    // A standalone open primitive has no implicit closing segment. Some
    // readers close every path bracket, even for StrokePath.
    fn stroke_geometry(&mut self, path: &BezPath, bounds: RectL) -> Result<()> {
        if let [PathEl::MoveTo(start), segments @ ..] = path.elements() {
            if !segments.is_empty() && segments.iter().all(|el| matches!(el, PathEl::LineTo(_))) {
                let points = path
                    .iter()
                    .map(|el| match el {
                        PathEl::MoveTo(p) | PathEl::LineTo(p) => point(p),
                        _ => unreachable!(),
                    })
                    .collect::<Result<Vec<_>>>()?;
                return self.push(&Record::Polyline(EmrPolyPointsL { bounds, points }));
            }
            if !segments.is_empty()
                && segments
                    .iter()
                    .all(|el| matches!(el, PathEl::QuadTo(..) | PathEl::CurveTo(..)))
            {
                let mut points = vec![point(*start)?];
                for segment in path.segments() {
                    operation::check()?;
                    let cubic = segment.to_cubic();
                    points.extend([point(cubic.p1)?, point(cubic.p2)?, point(cubic.p3)?]);
                }
                return self.push(&Record::PolyBezier(EmrPolyPointsL { bounds, points }));
            }
        }
        self.path(path, bounds)?;
        self.push(&Record::StrokePath(EmrStrokePath { bounds }))
    }

    fn header(&self) -> Result<EmfHeader> {
        let mut writer = Writer::new(Vec::new());
        EmfHeaderExtension1 {
            pixel_format_size: 0,
            pixel_format_offset: 0,
            opengl: 0,
        }
        .write_to(&mut writer)
        .map_err(sdk)?;
        EmfHeaderExtension2 {
            micrometers_x: 254_000,
            micrometers_y: 254_000,
        }
        .write_to(&mut writer)
        .map_err(sdk)?;
        Ok(EmfHeader {
            bounds: RectL {
                right: self.frame.right - 1,
                bottom: self.frame.bottom - 1,
                ..self.frame
            },
            frame: self.frame,
            signature: 0x464d_4520,
            version: 0x0001_0000,
            bytes: 0,
            records: 0,
            handles: 2,
            reserved: 0,
            description_chars: 0,
            description_offset: 0,
            palette_entries: 0,
            device: SizeL {
                cx: 25_400,
                cy: 25_400,
            },
            millimeters: SizeL { cx: 254, cy: 254 },
            extension: writer.into_inner(),
        })
    }
}

impl Device for Emf {
    fn clip(&mut self, mask: &ClipPath) -> Result<()> {
        self.push(&Record::SaveDc)?;
        if let Some(bounds) = rectangular(&mask.path) {
            self.push(&Record::IntersectClipRect(EmrIntersectClipRect {
                rect: rect(bounds)?,
            }))
        } else {
            self.rule(mask.rule)?;
            self.path(&mask.path, rect(mask.path.bounding_box())?)?;
            self.push(&Record::SelectClipPath(EmrSelectClipPath {
                region_mode: 1,
            }))
            // RGN_AND
        }
    }

    fn restore(&mut self) -> Result<()> {
        self.push(&Record::RestoreDc(EmrRestoreDc { saved_dc: -1 }))
    }

    fn fill(&mut self, path: &BezPath, rule: FillRule, rgb: [u8; 3], _: &[ClipPath]) -> Result<()> {
        let bounds = rect(path.bounding_box())?;
        self.rule(rule)?;
        self.push(&Record::CreateBrushIndirect(EmrCreateBrushIndirect {
            object_index: 1,
            brush_style: 0,
            color: color(rgb),
            brush_hatch: 0,
        }))?;
        self.select(1)?;
        self.path(path, bounds)?;
        self.push(&Record::FillPath(EmrFillPath { bounds }))?;
        self.release(NULL_BRUSH)
    }

    fn stroke(
        &mut self,
        path: &BezPath,
        style: &PublicationStroke,
        map: Affine,
        rgb: [u8; 3],
    ) -> Result<bool> {
        let [xx, yx, xy, yy, _, _] = map.as_coeffs();
        let scale = xx.hypot(yx);
        // GDI user styles have no phase and at most 16 entries. A nonsimilarity
        // transforms a circular pen into an ellipse. Expand those strokes instead.
        if (scale - xy.hypot(yy)).abs() > scale * 1e-12
            || (xx * xy + yx * yy).abs() > scale * scale * 1e-12
            || style.dash_offset != 0.
            || style.dashes.len() > 16
            || style.dashes.len() % 2 == 1
        {
            return Ok(false);
        }
        let units = |v: f64| {
            coordinate(v * scale * SCALE)
                .and_then(|n| u32::try_from(n).map_err(|_| failure("negative pen dimension")))
        };
        let width = units(style.width)?;
        let style_entries = style
            .dashes
            .iter()
            .copied()
            .map(units)
            .collect::<Result<Vec<_>>>()?;
        if width == 0 || style_entries.contains(&0) {
            return Ok(false);
        }
        let cap = match style.cap {
            LineCap::Round => 0,
            LineCap::Square => 0x100,
            LineCap::Butt => 0x200,
        };
        let join = match style.join {
            LineJoin::Round => 0,
            LineJoin::Bevel => 0x1000,
            LineJoin::Miter => 0x2000,
        };
        let pen_style = 0x0001_0000 | cap | join | if style_entries.is_empty() { 0 } else { 7 };
        let mut margin = style.width * scale;
        if style.join == LineJoin::Miter {
            // MS-EMF §2.3.11.21 stores an unsigned integer. GDI+ interprets
            // FLOAT bits as a huge limit and can drop the entire stroke.
            // Keep a conservative ceiling for zoomed playback and outline
            // fractional limits instead of changing the join by rounding.
            let limit = style.miter_limit;
            if limit.fract() != 0. || !(1. ..=f64::from(u16::MAX)).contains(&limit) {
                return Ok(false);
            }
            margin *= (limit / 2.).max(1.);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked positive integral limit"
            )]
            self.push(&Record::SetMiterLimit(EmrSetMiterLimit {
                miter_limit: limit as u32,
            }))?;
        }
        self.push(&Record::ExtCreatePen(EmrExtCreatePen {
            object_index: 1,
            bitmap_info_offset: 0,
            bitmap_info_size: 0,
            bitmap_bits_offset: 0,
            bitmap_bits_size: 0,
            pen_style,
            width,
            brush_style: 0,
            color: color(rgb),
            brush_hatch: 0,
            style_entries,
            bitmap_buffer: Vec::new(),
        }))?;
        self.select(1)?;
        let path = map * path;
        let bounds = rect(path.bounding_box().inflate(margin, margin))?;
        self.stroke_geometry(&path, bounds)?;
        self.release(NULL_PEN)?;
        Ok(true)
    }

    fn bitmap(&mut self, mut dib: Dib) -> Result<()> {
        let bounds = rect(dib.destination)?;
        let dim =
            |x| i32::try_from(x).map_err(|_| failure("EMF bitmap exceeds signed 32-bit range"));
        let span = |a: i32, b: i32| {
            b.checked_sub(a)
                .filter(|n| *n > 0)
                .ok_or_else(|| failure("EMF bitmap destination exceeds device grid"))
        };
        let bitmap_bits = dib.data.split_off(40);
        self.push(&Record::StretchDiBits(EmrStretchDiBits {
            bounds,
            dest: PointL {
                x: bounds.left,
                y: bounds.top,
            },
            source: BitmapSourceBounds {
                x: 0,
                y: 0,
                width: dim(dib.width)?,
                height: dim(dib.height)?,
            },
            color_usage: 0,
            raster_operation: dib.operation,
            dest_size: SizeL {
                cx: span(bounds.left, bounds.right)?,
                cy: span(bounds.top, bounds.bottom)?,
            },
            bitmap: EmrBitmapBuffer {
                undefined_space_before_bitmap_info: Vec::new(),
                bitmap_info: dib.data,
                undefined_space_before_bitmap_bits: Vec::new(),
                bitmap_bits,
            },
            padding: Vec::new(),
        }))
    }

    fn finish(mut self) -> Result<Vec<u8>> {
        self.push(&Record::Eof(EmrEof {
            palette_entries_offset: 0,
            palette_prefix: Vec::new(),
            palette_entries: Vec::new(),
            palette_suffix: Vec::new(),
            size_last: 20,
        }))?;
        let mut header = self.header()?;
        self.records
            .insert(0, Record::Header(header.clone()).to_record().map_err(sdk)?);
        let mut file = EmfMetafile {
            records: self.records,
            trailing_data: Vec::new(),
        };
        header.bytes = file.computed_bytes().map_err(sdk)?;
        header.records = file.computed_record_count().map_err(sdk)?;
        file.records[0] = Record::Header(header).to_record().map_err(sdk)?;
        file.to_bytes().map_err(sdk)
    }
}
