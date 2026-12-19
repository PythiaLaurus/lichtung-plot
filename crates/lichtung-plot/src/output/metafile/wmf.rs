//! Placeable WMF. The active pen is always PS_NULL. All strokes, including
//! cap, join and phase, have already been expanded in their local coordinates.
use super::{color, coordinate, failure, rectangular, sdk, winding, ClipPath, Device, Dib};
use crate::{
    operation,
    render::region::{union_clipped_regions, RegionComponent, RegionTarget},
    style::FillRule,
    Result,
};
use emfsdk::{
    types::{ColorRef, PointS},
    wmf::{
        WmfCreatePenIndirectRecord, WmfEofRecord, WmfHeader, WmfI16Record, WmfLogBrushObject,
        WmfMetafile, WmfObjectIndexRecord, WmfPenObject, WmfPlaceableHeader, WmfPointRecord,
        WmfPolyPointsRecord, WmfPolyPolygonRecord, WmfRecord, WmfRecordData as Record,
        WmfRectRecord, WmfStretchDibRecord, WmfU16Record,
    },
};
use kurbo::{BezPath, PathEl, Point, Rect, Shape};
use std::collections::BTreeMap;

pub(super) struct Wmf {
    units: u16,
    extent: WmfPointRecord,
    records: Vec<WmfRecord>,
    brushes: BTreeMap<[u8; 3], u16>,
}

fn word(value: u16) -> WmfU16Record {
    WmfU16Record {
        value,
        reserved: Vec::new(),
    }
}
fn overflow() -> crate::Error {
    failure("WMF signed 16-bit grid exceeded; reduce units_per_inch or choose EMF")
}
fn units(value: f64, per_inch: u16) -> Result<i16> {
    i16::try_from(coordinate(value * f64::from(per_inch) / 96.).map_err(|_| overflow())?)
        .map_err(|_| overflow())
}

impl Wmf {
    pub(super) fn new(size: (f64, f64), per_inch: u16) -> Result<Self> {
        let extent = WmfPointRecord {
            x: units(size.0, per_inch)?,
            y: units(size.1, per_inch)?,
        };
        if extent.x <= 0 || extent.y <= 0 {
            return Err(failure("page is smaller than the WMF logical grid"));
        }
        let mut this = Self {
            units: per_inch,
            extent,
            records: Vec::new(),
            brushes: BTreeMap::new(),
        };
        this.push(&Record::SetMapMode(word(8)))?; // MM_ANISOTROPIC
        this.push(&Record::SetWindowOrg(WmfPointRecord { x: 0, y: 0 }))?;
        this.push(&Record::SetWindowExt(extent))?;
        this.push(&Record::SetStretchBltMode(word(3)))?; // COLORONCOLOR
        this.push(&Record::CreatePenIndirect(WmfCreatePenIndirectRecord {
            pen: WmfPenObject {
                pen_style: 5,
                width: PointS { x: 0, y: 0 },
                color_ref: ColorRef::default(),
            },
            trailing_data: Vec::new(),
        }))?;
        this.push(&Record::SelectObject(WmfObjectIndexRecord { index: 0 }))?;
        Ok(this)
    }

    fn push(&mut self, data: &Record<'_>) -> Result<()> {
        self.records.push(data.to_record().map_err(sdk)?);
        Ok(())
    }
    fn brush(&mut self, rgb: [u8; 3]) -> Result<()> {
        let index = if let Some(&index) = self.brushes.get(&rgb) {
            index
        } else {
            let index = u16::try_from(self.brushes.len() + 1)
                .map_err(|_| failure("WMF brush table overflow"))?;
            self.push(&Record::CreateBrushIndirect(WmfLogBrushObject {
                brush_style: 0,
                color_ref: color(rgb),
                brush_hatch: 0,
            }))?;
            self.brushes.insert(rgb, index);
            index
        };
        self.push(&Record::SelectObject(WmfObjectIndexRecord { index }))
    }
    fn point(&self, p: Point) -> Result<PointS> {
        Ok(PointS {
            x: units(p.x, self.units)?,
            y: units(p.y, self.units)?,
        })
    }
    fn rect(&self, r: Rect) -> Result<WmfRectRecord> {
        Ok(WmfRectRecord {
            left: units(r.x0, self.units)?,
            top: units(r.y0, self.units)?,
            right: units(r.x1, self.units)?,
            bottom: units(r.y1, self.units)?,
        })
    }

    // Flatten each Bézier with an error budget of a quarter logical unit.
    // Compound contours remain one PolyPolygon so winding and holes survive.
    fn polygons(&mut self, path: &BezPath) -> Result<()> {
        let mut points = Vec::new();
        let mut counts = Vec::new();
        for subpath in path.subpaths() {
            operation::check()?;
            let mut vertices = Vec::new();
            kurbo::flatten(subpath.iter().copied(), 24. / f64::from(self.units), |el| {
                if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el {
                    vertices.push(p);
                }
            });
            let start = points.len();
            for p in vertices {
                let pt = self.point(p)?;
                if points.len() == start || points.last() != Some(&pt) {
                    points.push(pt);
                }
            }
            if points.len() > start && points[start] == points[points.len() - 1] {
                points.pop();
            }
            if points.len() - start < 3 {
                points.truncate(start);
                continue;
            }
            counts.push(
                u16::try_from(points.len() - start)
                    .map_err(|_| failure("WMF contour exceeds 65535 points; choose EMF"))?,
            );
        }
        if counts.is_empty() {
            return Ok(());
        }
        if counts.len() == 1 && i16::try_from(points.len()).is_ok() {
            self.push(&Record::Polygon(WmfPolyPointsRecord { points }))
        } else {
            self.push(&Record::PolyPolygon(WmfPolyPolygonRecord {
                points_per_polygon: counts,
                points,
            }))
        }
    }
}

// WMF has no SelectClipPath. Intersect nonrectangular clips in vector space
// before reducing precision. This also trims off-sheet coordinates that would
// otherwise overflow even though the requested page is representable.
fn clipped(path: &BezPath, rule: FillRule, masks: &[ClipPath]) -> Result<BezPath> {
    let mut components = vec![RegionComponent {
        path,
        fill_rule: rule,
    }];
    components.extend(masks.iter().map(|mask| RegionComponent {
        path: &mask.path,
        fill_rule: mask.rule,
    }));
    let clips = (1..components.len()).collect::<Vec<_>>();
    union_clipped_regions(
        &components,
        &[RegionTarget {
            shape: 0,
            clips: &clips,
        }],
    )
}

impl Device for Wmf {
    fn clip(&mut self, mask: &ClipPath) -> Result<()> {
        self.push(&Record::SaveDc)?;
        let bounds = mask.path.bounding_box();
        let frame = Rect::from_origin_size(
            Point::ORIGIN,
            (
                f64::from(self.extent.x) * 96. / f64::from(self.units),
                f64::from(self.extent.y) * 96. / f64::from(self.units),
            ),
        );
        self.push(&Record::IntersectClipRect(
            self.rect(bounds.intersect(frame))?,
        ))
    }
    fn restore(&mut self) -> Result<()> {
        self.push(&Record::RestoreDc(WmfI16Record { value: -1 }))
    }

    fn fill(
        &mut self,
        path: &BezPath,
        rule: FillRule,
        rgb: [u8; 3],
        masks: &[ClipPath],
    ) -> Result<()> {
        self.brush(rgb)?;
        if masks.iter().any(|m| rectangular(&m.path).is_none())
            || self.rect(path.control_box()).is_err()
        {
            let shape = clipped(path, rule, masks)?;
            self.push(&Record::SetPolyFillMode(word(winding(FillRule::NonZero))))?;
            self.polygons(&shape)
        } else {
            self.push(&Record::SetPolyFillMode(word(winding(rule))))?;
            self.polygons(path)
        }
    }

    fn bitmap(&mut self, dib: Dib) -> Result<()> {
        let bounds = self.rect(dib.destination)?;
        let dimension = |v| {
            i16::try_from(v).map_err(|_| {
                failure("WMF DIB dimensions exceed 32767 samples; reduce raster_dpi or choose EMF")
            })
        };
        let span = |a: i16, b: i16| b.checked_sub(a).filter(|v| *v > 0).ok_or_else(overflow);
        self.push(&Record::StretchDib(WmfStretchDibRecord {
            raster_operation: dib.operation,
            color_usage: 0,
            src_height: dimension(dib.height)?,
            src_width: dimension(dib.width)?,
            y_src: 0,
            x_src: 0,
            dest_height: span(bounds.top, bounds.bottom)?,
            dest_width: span(bounds.left, bounds.right)?,
            y_dest: bounds.top,
            x_dest: bounds.left,
            dib: dib.data,
        }))
    }

    fn finish(mut self) -> Result<Vec<u8>> {
        self.push(&Record::Eof(WmfEofRecord {
            trailing_data: Vec::new(),
        }))?;
        let placeable = WmfPlaceableHeader {
            key: 0x9ac6_cdd7,
            handle: 0,
            left: 0,
            top: 0,
            right: self.extent.x,
            bottom: self.extent.y,
            inch: self.units,
            reserved: 0,
            checksum: 0,
        }
        .with_computed_checksum();
        let mut file = WmfMetafile {
            placeable_header: Some(placeable),
            header: WmfHeader {
                metafile_type: 1,
                header_size_words: 9,
                version: 0x0300,
                file_size_words: 0,
                number_of_objects: 0,
                max_record_words: 0,
                number_of_parameters: 0,
            },
            records: self.records,
            trailing_data: Vec::new(),
        };
        file.header.file_size_words = file.computed_file_size_words().map_err(sdk)?;
        file.header.number_of_objects = file.computed_number_of_objects().map_err(sdk)?;
        file.header.max_record_words = file.computed_max_record_words().map_err(sdk)?;
        file.to_bytes().map_err(sdk)
    }
}
