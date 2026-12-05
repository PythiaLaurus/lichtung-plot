//! Portable authored display values and their actual local text programs.

use toml_edit::{InlineTable, Item, Value};

use crate::{
    coordinates::{DataAreaCorner, DataCoordinate, DataPosition},
    plots::LabelEndpoints,
    text::{
        position::{Coordinate, DataValue, Position},
        roles::TextRoles,
        TextAnchor, TextBounds, TextCoordinate, TextDirection, TextElision, TextEllipsis,
        TextFailure, TextFit, TextFitGrouping, TextFitPriority, TextLayout, TextOffset,
        TextOffsetFrame, TextOrientation, TextOverflow, TextOverlap, TextPosition, TextRotation,
        TextRotationMode, TextVisibility, TextWrapping,
    },
    Result, Text,
};

use super::codec::{
    choice, default_field, encode_field, field, invalid, record, retained, table, Codec,
};

choice!(TextFitGrouping {Independent=>"independent",Uniform=>"uniform"});
choice!(TextFitPriority {ContentFirst=>"content_first",PreferredSizeFirst=>"preferred_size_first"});
choice!(TextDirection {Auto=>"auto",LeftToRight=>"left_to_right",RightToLeft=>"right_to_left"});
choice!(TextRotationMode {RotateAboutAnchor=>"rotate_about_anchor",AlignAfterRotation=>"align_after_rotation"});
choice!(TextOffsetFrame {Screen=>"screen",TextLocal=>"text_local"});
choice!(TextWrapping {Legal=>"legal",NoSoftWrap=>"no_soft_wrap"});
choice!(TextElision {Start=>"start",Middle=>"middle",End=>"end",Left=>"left",Right=>"right"});
choice!(TextFailure {Error=>"error",Hide=>"hide",Clip=>"clip",Visible=>"visible"});
choice!(TextOverlap {RequireNonOverlap=>"require_non_overlap",Allow=>"allow"});
choice!(LabelEndpoints {None=>"none",First=>"first",Last=>"last",Both=>"both"});
choice!(DataAreaCorner {TopLeft=>"top_left",TopRight=>"top_right",BottomLeft=>"bottom_left",BottomRight=>"bottom_right"});

impl Codec for Text {
    fn encode(&self) -> Value {
        if self.is_provided() && self.get_style().is_none() && self.get_layout().is_none() {
            return Value::from(self.as_str());
        }
        let mut fields = InlineTable::new();
        if self.is_provided() {
            fields.insert("source", Value::from(self.as_str()));
        }
        if let Some(style) = self.get_style() {
            fields.insert("style", style.encode());
        }
        if let Some(layout) = self.get_layout() {
            fields.insert("layout", layout.encode());
        }
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(source) = item.as_str() {
            return Ok(Self::new(source));
        }
        let fields = table(item, &["source", "style", "layout"])?;
        let mut value = fields
            .get("source")
            .map(|item| String::decode(item, None).map(Self::new))
            .transpose()?
            .unwrap_or(Self::UNSET);
        if let Some(style) = fields.get("style") {
            value = value.style(crate::theme::TextTheme::decode(style, None)?);
        }
        if let Some(layout) = fields.get("layout") {
            value = value.layout(TextLayout::decode(layout, None)?);
        }
        Ok(value)
    }
}

macro_rules! layout_codec {
    ($($name:ident => $getter:ident),+ $(,)?) => {
        impl Codec for TextLayout {
            fn encode(&self) -> Value {
                let mut fields = InlineTable::new();
                $(if let Some(value) = self.$getter() {
                    fields.insert(stringify!($name), value.encode());
                })+
                fields.into()
            }
            fn decode(item:&Item, _:Option<Self>)->Result<Self>{
                let fields = table(item, &[$(stringify!($name)),+])?;
                let mut value = Self::default();
                $(if let Some(item)=fields.get(stringify!($name)) {
                    value=value.$name(Codec::decode(item,None)
                        .map_err(|error|error.with_prefix(stringify!($name)))?);
                })+
                Ok(value)
            }
        }
    };
}

layout_codec! {
    alignment=>get_alignment,fit=>get_fit,fit_priority=>get_fit_priority,
    direction=>get_direction,orientation=>get_orientation,rotation_mode=>get_rotation_mode,
    anchor=>get_anchor,offset=>get_offset,bounds=>get_bounds,wrapping=>get_wrapping,
    overflow=>get_overflow,overlap=>get_overlap,visibility=>get_visibility,
}

impl Codec for TextFit {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        if let Some(minimum) = self.get_minimum() {
            fields.insert("min", minimum.encode());
        }
        if let Some(maximum) = self.get_maximum() {
            fields.insert("max", maximum.encode());
        }
        fields.insert("grouping", self.get_grouping().encode());
        fields.into()
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["min", "max", "grouping"])?;
        let value = match (
            field(fields, "min", Some(None))?,
            field(fields, "max", Some(None))?,
        ) {
            (None, None) => Self::fixed(),
            (Some(min), None) => Self::shrink_to(min)?,
            (Some(min), Some(max)) => Self::range(min, max)?,
            (None, Some(_)) => return Err(invalid("text fit maximum requires a minimum")),
        };
        Ok(value.grouping(field(
            fields,
            "grouping",
            Some(TextFitGrouping::Independent),
        )?))
    }
}

impl Codec for TextRotation {
    fn encode(&self) -> Value {
        self.get_degrees().encode()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        Self::degrees(f64::decode(item, None)?)
    }
}

impl Codec for TextOrientation {
    fn encode(&self) -> Value {
        if let Some(rotation) = self.get_fixed_rotation() {
            return rotation.encode();
        }
        let mut fields = InlineTable::new();
        if let Some((from, to)) = self.get_data_direction() {
            fields.insert("from", from.encode());
            fields.insert("to", to.encode());
        } else if let Some(angles) = self.get_automatic_angles() {
            fields.insert("angles", super::codec::array(angles));
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_float().is_some() || item.as_integer().is_some() {
            return TextRotation::decode(item, None).map(Self::fixed);
        }
        let fields = table(item, &["from", "to", "angles"])?;
        if fields.contains_key("angles") {
            table(item, &["angles"])?;
            field(fields, "angles", None).map(Self::automatic_ticks)
        } else {
            Ok(Self::data_direction(
                field(fields, "from", None)?,
                field(fields, "to", None)?,
            ))
        }
    }
}

impl Codec for DataCoordinate {
    fn encode(&self) -> Value {
        match &self.0 {
            DataValue::Numeric(value) => value.get().encode(),
            DataValue::Category(category) => category.encode(),
            DataValue::Series(category, series) => {
                let mut fields = InlineTable::new();
                fields.insert("category", category.encode());
                fields.insert("series", series.encode());
                fields.into()
            }
        }
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if let Some(value) = item.as_str() {
            return Ok(Self::category(value));
        }
        if item.as_integer().is_some() || item.as_float().is_some() {
            return Self::numeric(f64::decode(item, None)?);
        }
        let fields = table(item, &["category", "series"])?;
        Ok(Self::category_series(
            field::<String>(fields, "category", None)?,
            field::<String>(fields, "series", None)?,
        ))
    }
}

impl Codec for DataPosition {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("x", self.get_x().encode());
        fields.insert("y", self.get_y().encode());
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["x", "y"])?;
        Ok(Self::new(
            field(fields, "x", None)?,
            field(fields, "y", None)?,
        ))
    }
}

impl Codec for TextCoordinate {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match &self.0 {
            Coordinate::Data(value) => fields.insert("data", value.encode()),
            Coordinate::Panel(value) => fields.insert("panel_fraction", value.get().encode()),
            Coordinate::Figure(value) => fields.insert("figure_fraction", value.get().encode()),
        };
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["data", "panel_fraction", "figure_fraction"])?;
        if fields.len() != 1 {
            return Err(invalid("text coordinate requires one reference frame"));
        }
        if let Some(value) = fields.get("data") {
            DataCoordinate::decode(value, None).map(Self::data)
        } else if let Some(value) = fields.get("panel_fraction") {
            Self::data_area_fraction(f64::decode(value, None)?)
        } else {
            Self::figure_fraction(field(fields, "figure_fraction", None)?)
        }
    }
}

impl Codec for TextPosition {
    fn encode(&self) -> Value {
        match &self.0 {
            Position::Corner(value) => value.encode(),
            Position::Coordinates(x, y) => {
                let mut fields = InlineTable::new();
                fields.insert("x", x.encode());
                fields.insert("y", y.encode());
                fields.into()
            }
        }
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        if item.as_str().is_some() {
            return DataAreaCorner::decode(item, None).map(Self::corner);
        }
        let fields = table(item, &["x", "y"])?;
        Ok(Self::new(
            field(fields, "x", None)?,
            field(fields, "y", None)?,
        ))
    }
}

impl Codec for TextAnchor {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("horizontal", self.get_horizontal().encode());
        let vertical = self.get_vertical_fraction().map_or_else(
            || {
                Value::from(if self.is_first_baseline() {
                    "first_baseline"
                } else {
                    "center_baseline"
                })
            },
            |value| value.encode(),
        );
        fields.insert("vertical", vertical);
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["horizontal", "vertical"])?;
        let horizontal = field(fields, "horizontal", None)?;
        let vertical = fields
            .get("vertical")
            .ok_or_else(|| invalid("text anchor requires vertical"))?;
        match vertical.as_str() {
            Some("first_baseline") => Self::first_baseline(horizontal),
            Some("center_baseline") => Self::center_baseline(horizontal),
            _ => Self::fractions(horizontal, f64::decode(vertical, None)?),
        }
    }
}

record!(TextOffset {dx=>get_dx[copy],dy=>get_dy[copy],frame=>get_frame[copy]});
record!(TextBounds {max_width=>get_max_width[optional_copy],max_height=>get_max_height[optional_copy],max_lines=>get_max_lines[optional_copy]});

impl Codec for TextEllipsis {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("position", self.get_position().encode());
        fields.insert("marker", Value::from(self.get_marker()));
        fields.insert("max_lines", self.get_max_lines().encode());
        if let Some(distinct) = self.get_distinct() {
            fields.insert("distinct", distinct.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["position", "marker", "max_lines", "distinct"])?;
        let mut value = Self::new(field(fields, "position", None)?);
        let marker = field::<String>(fields, "marker", Some(value.get_marker().to_owned()))?;
        let max_lines = field(fields, "max_lines", Some(value.get_max_lines()))?;
        value = value.marker(marker).max_lines(max_lines);
        if let Some(distinct) = fields.get("distinct") {
            value = value.distinct(bool::decode(distinct, None)?);
        }
        Ok(value)
    }
}

impl Codec for TextOverflow {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("failure", self.get_failure().encode());
        if let Some(ellipsis) = self.get_ellipsis() {
            fields.insert("ellipsis", ellipsis.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["failure", "ellipsis"])?;
        let failure = field(fields, "failure", Some(TextFailure::Error))?;
        if let Some(ellipsis) = fields.get("ellipsis") {
            return Ok(Self::ellipsis(
                TextEllipsis::decode(ellipsis, None)?,
                failure,
            ));
        }
        Ok(match failure {
            TextFailure::Error => Self::complete(),
            TextFailure::Hide => Self::hide(),
            TextFailure::Clip => Self::clip(),
            TextFailure::Visible => Self::visible(),
        })
    }
}

impl Codec for TextVisibility {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        let kind = if self.is_hidden() {
            "hidden"
        } else if let Some((stride, offset)) = self.get_every() {
            fields.insert("stride", stride.encode());
            fields.insert("offset", offset.encode());
            "every"
        } else if self.is_greedy() {
            "greedy"
        } else if self.is_parity() {
            "parity"
        } else {
            "all"
        };
        fields.insert("kind", kind.into());
        if self.get_endpoints() != LabelEndpoints::None {
            fields.insert("endpoints", self.get_endpoints().encode());
        }
        if self.is_greedy() || self.is_parity() {
            fields.insert("separation", self.get_separation().encode());
        }
        if let Some(value) = self.get_boundary_tolerance() {
            fields.insert("boundary_tolerance", value.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &[
                "kind",
                "stride",
                "offset",
                "endpoints",
                "separation",
                "boundary_tolerance",
            ],
        )?;
        let kind = field::<String>(fields, "kind", None)?;
        let allowed = match kind.as_str() {
            "all" | "hidden" => &["kind", "boundary_tolerance"][..],
            "every" => &[
                "kind",
                "stride",
                "offset",
                "endpoints",
                "boundary_tolerance",
            ],
            "greedy" | "parity" => &["kind", "endpoints", "separation", "boundary_tolerance"],
            _ => return Err(invalid("unknown text visibility program")),
        };
        table(item, allowed)?;
        let endpoints = field(fields, "endpoints", Some(LabelEndpoints::None))?;
        let mut value = match kind.as_str() {
            "all" => Self::all(),
            "hidden" => Self::hidden(),
            "every" => Self::every(
                field(fields, "stride", None)?,
                field(fields, "offset", Some(0))?,
                endpoints,
            )?,
            "greedy" => Self::greedy(endpoints),
            "parity" => Self::parity(endpoints),
            _ => unreachable!("validated visibility"),
        };
        if let Some(separation) = fields.get("separation") {
            value = value.separation(f64::decode(separation, None)?)?;
        }
        value.boundary_tolerance(field(fields, "boundary_tolerance", Some(None))?)
    }
}

macro_rules! role_layouts {
    ($($name:ident=>$field:ident $( [$index:expr] )?),+ $(,)?)=>{
        impl Codec for TextRoles{
            fn encode(&self)->Value {
                let mut fields=InlineTable::new();
                $(if let Some(value)=&self.$field $([$index])?{
                    fields.insert(stringify!($name),value.encode());
                })+
                fields.into()
            }
            fn decode(item:&Item,_:Option<Self>)->Result<Self>{
                let fields=table(item,&[$(stringify!($name)),+])?;
                let mut roles=Self::default();
                $(roles.$field $([$index])? = field(fields,stringify!($name),Some(None))?;)+
                Ok(roles)
            }
        }
    }
}
role_layouts! {
    x_tick=>ticks[0],y_tick=>ticks[1],facet_row=>facet[0],facet_column=>facet[1],
    matrix_row=>matrix[0],matrix_column=>matrix[1],guide_title=>guide[0],
    guide_entry=>guide[1],guide_number=>guide[2],value=>value,null_row=>null_row,
    estimate=>estimate,total=>total,significance=>significance,
}

impl Codec for crate::spec::PlotTextAnnotation {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("position", self.position().encode());
        fields.insert("text", self.content().encode());
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["position", "text"])?;
        Self::at(
            field(fields, "position", None)?,
            field::<Text>(fields, "text", None)?,
        )
    }
}

impl Codec for crate::spec::HeatmapNullRowAnnotation {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("row", Value::from(self.row_label()));
        fields.insert("text", self.content().encode());
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["row", "text"])?;
        Self::new(
            field::<String>(fields, "row", None)?,
            field::<Text>(fields, "text", None)?,
        )
    }
}

impl Codec for crate::spec::WaterfallLabels {
    fn encode(&self) -> Value {
        let [base, terminal] = self.contents();
        let mut fields = InlineTable::new();
        fields.insert("base", base.encode());
        fields.insert("terminal", terminal.encode());
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["base", "terminal"])?;
        Self::new(
            field::<Text>(fields, "base", None)?,
            field::<Text>(fields, "terminal", None)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_text_programs_preserve_every_branch_and_presence() {
        use crate::text::TextAlignment;
        let layout = TextLayout::default()
            .alignment(TextAlignment::End)
            .fit(
                TextFit::range(8., 18.)
                    .unwrap()
                    .grouping(TextFitGrouping::Uniform),
            )
            .fit_priority(TextFitPriority::PreferredSizeFirst)
            .direction(TextDirection::RightToLeft)
            .rotation_mode(TextRotationMode::AlignAfterRotation)
            .anchor(TextAnchor::center_baseline(-0.25).unwrap())
            .offset(TextOffset::new(-5., 2.5, TextOffsetFrame::TextLocal).unwrap())
            .bounds(TextBounds::new(Some(120.), Some(0.), None).unwrap())
            .wrapping(TextWrapping::NoSoftWrap)
            .overflow(TextOverflow::ellipsis(
                TextEllipsis::new(TextElision::Middle)
                    .marker("...")
                    .max_lines(None)
                    .distinct(false),
                TextFailure::Hide,
            ))
            .overlap(TextOverlap::Allow)
            .visibility(
                TextVisibility::parity(LabelEndpoints::Both)
                    .separation(1.5)
                    .unwrap()
                    .boundary_tolerance(Some(-2.))
                    .unwrap(),
            );
        let from = DataPosition::new(
            DataCoordinate::category_series("a", "s"),
            DataCoordinate::numeric(0.).unwrap(),
        );
        let to = DataPosition::new(
            DataCoordinate::category("b"),
            DataCoordinate::numeric(3.).unwrap(),
        );
        for orientation in [
            TextOrientation::fixed(TextRotation::degrees(315.).unwrap()),
            TextOrientation::data_direction(from, to),
            TextOrientation::automatic_ticks(vec![
                TextRotation::horizontal(),
                TextRotation::tilt_up(),
            ]),
            TextOrientation::automatic_ticks(Vec::new()),
        ] {
            let text =
                Text::new("Original\r\nsource").layout(layout.clone().orientation(orientation));
            assert_eq!(
                Text::decode(&Item::Value(text.encode()), None).unwrap(),
                text
            );
        }
        for visibility in [
            TextVisibility::all(),
            TextVisibility::hidden(),
            TextVisibility::every(3, 2, LabelEndpoints::First).unwrap(),
            TextVisibility::greedy(LabelEndpoints::Last)
                .separation(2.)
                .unwrap(),
        ] {
            let text = Text::UNSET.layout(TextLayout::default().visibility(visibility));
            assert_eq!(
                Text::decode(&Item::Value(text.encode()), None).unwrap(),
                text
            );
        }
        let text = Text::UNSET.layout(TextLayout::default());
        assert_eq!(
            Text::decode(&Item::Value(text.encode()), None).unwrap(),
            text
        );
        assert_ne!(text, Text::UNSET);
    }
}
