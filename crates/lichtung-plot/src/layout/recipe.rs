//! Portable semantic coordinates and paint-boundary addresses.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    coordinates::AxisRef,
    data::RawKey,
    elements::LayerSlot,
    recipe::codec::{array, array_items, choice, field, invalid, table, Codec},
    Result,
};

use super::{
    paint::{BoundaryRef, PaintBatchRef, PaintRole},
    place::{Anchor, BoxTarget, PlacePoint, PointTarget, RectAxisPosition, RectTarget},
    report::{LayoutRole, Rect, RectRef, RefKind},
    FacetCell, Insets, MarginalRegion, PanelPath, PanelStep,
};

choice!(AxisRef {X=>"x",Y=>"y"});
choice!(MarginalRegion {Joint=>"joint",Top=>"top",Right=>"right"});
choice!(LayoutRole {
    Viewport=>"viewport",Grid=>"grid",Panel=>"panel",PlotArea=>"plot_area",TextPanel=>"text_panel",
    ImagePanel=>"image_panel",FrozenPanel=>"frozen_panel",ObjectFrame=>"object_frame",ReservedSlot=>"reserved_slot",VacantSlot=>"vacant_slot",
    Title=>"title",Subtitle=>"subtitle",Caption=>"caption",Legend=>"legend",SharedLegend=>"shared_legend",
    ColumnHeader=>"column_header",RowHeader=>"row_header",RowTitle=>"row_title",FacetStrip=>"facet_strip"
});
choice!(PaintRole {
    RootSurface=>"root_surface",PanelSurface=>"panel_surface",Grid=>"grid",Body=>"body",Primary=>"primary",
    Overlay=>"overlay",Annotation=>"annotation",Significance=>"significance",Axes=>"axes",Legend=>"legend",
    Prose=>"prose",TextPanel=>"text_panel",ImagePanel=>"image_panel",FrozenPanel=>"frozen_panel",
    Headers=>"headers",RowTitles=>"row_titles",FacetStrip=>"facet_strip",SharedAxes=>"shared_axes",
    SharedLegend=>"shared_legend",RootProse=>"root_prose"
});

fn record_value(key: &str, value: Value) -> Value {
    let mut fields = InlineTable::new();
    fields.insert(key, value);
    fields.into()
}

fn exact_pair<T: Codec>(item: &Item) -> Result<[T; 2]> {
    Vec::<T>::decode(item, None)?
        .try_into()
        .map_err(|_| invalid("expected exactly two coordinates"))
}

fn portable_key(item: &Item) -> Result<RawKey> {
    let key = RawKey::decode(item, None)?;
    crate::recipe::capture::portable_key(&key)?;
    Ok(key)
}

impl Codec for LayerSlot {
    fn encode(&self) -> Value {
        match self {
            Self::Primary => "primary".into(),
            Self::Added(index) => index.encode(),
        }
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str() == Some("primary") {
            Ok(Self::Primary)
        } else {
            usize::decode(item, None).map(Self::Added)
        }
    }
}

impl Codec for PanelPath {
    fn encode(&self) -> Value {
        if let [PanelStep::Named(name)] = self.steps() {
            return name.encode();
        }
        if let [PanelStep::Cell(row, column)] = self.steps() {
            return array(&[*row, *column]);
        }
        let values: toml_edit::Array = self
            .steps()
            .iter()
            .map(|step| match step {
                PanelStep::Named(name) => record_value("panel", name.encode()),
                PanelStep::Cell(row, column) => record_value("panel", array(&[*row, *column])),
                PanelStep::Facet(cell) => {
                    let value = if let Some(key) = cell.get_single() {
                        key.encode()
                    } else {
                        let (row, column) = cell.get_grid().expect("actual facet");
                        let mut fields = InlineTable::new();
                        fields.insert("row", row.encode());
                        fields.insert("column", column.encode());
                        fields.into()
                    };
                    record_value("facet", value)
                }
                PanelStep::Matrix(x, y) => {
                    let mut fields = InlineTable::new();
                    fields.insert("x", x.encode());
                    fields.insert("y", y.encode());
                    record_value("matrix", fields.into())
                }
                PanelStep::Marginal(region) => record_value("marginal", region.encode()),
            })
            .collect();
        values.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(name) = item.as_str() {
            return Ok(Self::root().panel_named(name));
        }
        if item
            .as_array()
            .is_some_and(|items| items.len() == 2 && items.iter().all(Value::is_integer))
        {
            let [row, column] = exact_pair(item)?;
            return Ok(Self::root().panel(row, column));
        }
        let mut path = Self::root();
        for item in array_items(item)? {
            let fields = table(item, &["panel", "facet", "matrix", "marginal"])?;
            if fields.len() != 1 {
                return Err(invalid(
                    "panel path segment requires exactly one typed selector",
                ));
            }
            let (kind, value) = fields.iter().next().expect("one path segment");
            path = match kind {
                "panel" => {
                    if let Some(name) = value.as_str() {
                        path.panel_named(name)
                    } else {
                        let [row, column] = exact_pair(value)?;
                        path.panel(row, column)
                    }
                }
                "facet" => {
                    let cell = if value.get("row").is_some() || value.get("column").is_some() {
                        let fields = table(value, &["row", "column"])?;
                        let row = fields
                            .get("row")
                            .ok_or_else(|| invalid("missing facet row"))?;
                        let column = fields
                            .get("column")
                            .ok_or_else(|| invalid("missing facet column"))?;
                        FacetCell::grid(portable_key(row)?, portable_key(column)?)
                    } else {
                        FacetCell::single(portable_key(value)?)
                    };
                    path.facet(cell)
                }
                "matrix" => {
                    let fields = table(value, &["x", "y"])?;
                    path.matrix(
                        portable_key(
                            fields
                                .get("x")
                                .ok_or_else(|| invalid("missing Matrix x variable"))?,
                        )?,
                        portable_key(
                            fields
                                .get("y")
                                .ok_or_else(|| invalid("missing Matrix y variable"))?,
                        )?,
                    )
                }
                "marginal" => path.marginal(MarginalRegion::decode(value, None)?),
                _ => unreachable!("validated selector"),
            };
        }
        Ok(path)
    }
}

impl Codec for Rect {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        for (name, value) in [
            ("left", self.left()),
            ("top", self.top()),
            ("width", self.width()),
            ("height", self.height()),
        ] {
            fields.insert(name, value.encode());
        }
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["left", "top", "width", "height"])?;
        Self::new(
            field(fields, "left", None)?,
            field(fields, "top", None)?,
            field(fields, "width", None)?,
            field(fields, "height", None)?,
        )
    }
}

impl Codec for RectRef {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        let role = match &self.0 {
            RefKind::Viewport => LayoutRole::Viewport,
            RefKind::Slot(row, column) => {
                fields.insert("row", row.encode());
                fields.insert("column", column.encode());
                fields.insert("role", "slot".into());
                return fields.into();
            }
            RefKind::Panel(path) | RefKind::PlotArea(path) => {
                fields.insert("owner", path.encode());
                if matches!(self.0, RefKind::Panel(_)) {
                    LayoutRole::Panel
                } else {
                    LayoutRole::PlotArea
                }
            }
            RefKind::Decoration(path, role, index) => {
                fields.insert("owner", path.encode());
                fields.insert("index", index.encode());
                *role
            }
        };
        fields.insert("role", role.encode());
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["role", "row", "column", "owner", "index"])?;
        if field::<String>(fields, "role", None)? == "slot" {
            table(item, &["role", "row", "column"])?;
            return Ok(Self::slot(
                field(fields, "row", None)?,
                field(fields, "column", None)?,
            ));
        }
        let role = field::<LayoutRole>(fields, "role", None)?;
        let owner = field(fields, "owner", Some(PanelPath::root()))?;
        Ok(match role {
            LayoutRole::Viewport => {
                table(item, &["role"])?;
                Self::viewport()
            }
            LayoutRole::Panel | LayoutRole::PlotArea => {
                table(item, &["role", "owner"])?;
                if role == LayoutRole::Panel {
                    Self::panel(owner)
                } else {
                    Self::plot_area(owner)
                }
            }
            role => {
                table(item, &["role", "owner", "index"])?;
                Self::decoration(&owner, role, field(fields, "index", Some(0))?)
            }
        })
    }
}

impl Codec for Anchor {
    fn encode(&self) -> Value {
        Value::from(match self {
            Self::TopLeft => "top_left",
            Self::Top => "top",
            Self::TopRight => "top_right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom_left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom_right",
            Self::Local(x, y) => return record_value("local", array(&[*x, *y])),
        })
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(value) = item.as_str() {
            return value.parse();
        }
        let fields = table(item, &["local"])?;
        let [x, y]: [f64; 2] = field::<Vec<f64>>(fields, "local", None)?
            .try_into()
            .map_err(|_| invalid("local anchor requires two coordinates"))?;
        Self::local(x, y)
    }
}

impl Codec for RectAxisPosition {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("rect", self.reference.encode());
        fields.insert("axis", self.axis.encode());
        fields.insert("fraction", self.fraction.encode());
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["rect", "axis", "fraction"])?;
        let rect: RectRef = field(fields, "rect", None)?;
        let fraction = field(fields, "fraction", None)?;
        match field(fields, "axis", None)? {
            AxisRef::X => rect.x(fraction),
            AxisRef::Y => rect.y(fraction),
        }
    }
}

impl Codec for PlacePoint {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match &self.target {
            PointTarget::Absolute((x, y)) if self.offset == (0., 0.) => return array(&[*x, *y]),
            PointTarget::Absolute((x, y)) => {
                fields.insert("xy", array(&[*x, *y]));
            }
            PointTarget::On(reference, anchor) => {
                fields.insert("on", reference.encode());
                fields.insert("anchor", anchor.encode());
            }
            PointTarget::Axes(x, y) => {
                fields.insert("x", x.encode());
                fields.insert("y", y.encode());
            }
        }
        if self.offset != (0., 0.) {
            fields.insert("offset", array(&[self.offset.0, self.offset.1]));
        }
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.is_array() {
            let [x, y] = exact_pair(item)?;
            return Self::xy(x, y);
        }
        let fields = table(item, &["xy", "on", "anchor", "x", "y", "offset"])?;
        let point = if let Some(xy) = fields.get("xy") {
            table(item, &["xy", "offset"])?;
            let [x, y] = exact_pair(xy)?;
            Self::xy(x, y)?
        } else if let Some(reference) = fields.get("on") {
            table(item, &["on", "anchor", "offset"])?;
            Self::on(
                RectRef::decode(reference, None)?,
                field(fields, "anchor", Some(Anchor::TopLeft))?,
            )
        } else {
            table(item, &["x", "y", "offset"])?;
            Self::axes(field(fields, "x", None)?, field(fields, "y", None)?)?
        };
        if let Some(offset) = fields.get("offset") {
            let [x, y] = exact_pair(offset)?;
            point.offset(x, y)
        } else {
            Ok(point)
        }
    }
}

impl Codec for BoxTarget {
    fn encode(&self) -> Value {
        let value = match &self.target {
            RectTarget::Absolute(rect) => rect.encode(),
            RectTarget::Reference(reference) => reference.encode(),
            RectTarget::Corners(points) => {
                let mut fields = InlineTable::new();
                fields.insert("top_left", points.0.encode());
                fields.insert("bottom_right", points.1.encode());
                fields.into()
            }
        };
        if self.inset == Insets::zero() {
            return value;
        }
        let mut fields = InlineTable::new();
        fields.insert("box", value);
        fields.insert("inset", self.inset.encode());
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let (target, inset) = if item.get("box").is_some() {
            let fields = table(item, &["box", "inset"])?;
            (
                fields.get("box").expect("actual target"),
                field::<Insets>(fields, "inset", Some(Insets::zero()))?,
            )
        } else {
            (item, Insets::zero())
        };
        for length in [
            inset.get_left(),
            inset.get_top(),
            inset.get_right(),
            inset.get_bottom(),
        ] {
            if length.unit() != super::LengthUnit::Px && length.value().as_f64() != 0. {
                return Err(invalid("placement box insets require CSS pixels"));
            }
        }
        let target = if target.get("role").is_some() {
            Self::from(RectRef::decode(target, None)?)
        } else if target.get("top_left").is_some() || target.get("bottom_right").is_some() {
            let fields = table(target, &["top_left", "bottom_right"])?;
            Self::corners(
                field(fields, "top_left", None)?,
                field(fields, "bottom_right", None)?,
            )
        } else {
            Self::from(Rect::decode(target, None)?)
        };
        Ok(target.inset(inset))
    }
}

impl Codec for PaintBatchRef {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("owner", self.owner().encode());
        fields.insert("role", self.role().encode());
        if let Some(layer) = self.layer() {
            fields.insert("layer", layer.encode());
        }
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["owner", "role", "layer"])?;
        Ok(Self::new(
            &field(fields, "owner", Some(PanelPath::root()))?,
            field(fields, "role", None)?,
            field(fields, "layer", Some(None))?,
        ))
    }
}

impl Codec for BoundaryRef {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("owner", self.owner().encode());
        if let Some(value) = self.behind() {
            fields.insert("behind", value.encode());
        }
        if let Some(value) = self.ahead() {
            fields.insert("ahead", value.encode());
        }
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["owner", "behind", "ahead"])?;
        Ok(Self {
            owner: field(fields, "owner", Some(PanelPath::root()))?,
            behind: field(fields, "behind", Some(None))?,
            ahead: field(fields, "ahead", Some(None))?,
        })
    }
}
