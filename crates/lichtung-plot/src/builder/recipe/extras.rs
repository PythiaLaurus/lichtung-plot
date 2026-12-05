//! Additional authored native plot policies and independent input domains.

use std::sync::Arc;

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    data::{EstimateStatus, EstimateStatusBinding},
    elements::{BarPointLayer, GuideGeometry, GuideSpec, PointLayer, SignificanceMarkStyle},
    plots::{HistogramComposite, HistogramKde, InteractionStyle},
    recipe::{
        capture::Capture,
        codec::{
            array_items, choice, default_field, encode_field, field, invalid, record, retained,
            table, Codec,
        },
        collection::CategoryRequest,
        declaration::{BindingRequirement, BindingValueType, Group},
        plot_input::CollectionMode,
        resolve::Resolver,
    },
    scales::{
        CategoricalColorMap, CategoricalColorScale, ColorDomain, ContinuousColorScale,
        ContinuousScaleKind,
    },
    spec::{FacetScales, FacetSpec},
    Result, Text,
};

use super::{ConfigurePlot, PlotDescription};

use BindingValueType::{Category, Numeric};

// All visual requests retain their original optional overrides.
record!(SignificanceMarkStyle {font_size=>get_font_size[copy],weight=>get_weight[copy],gap=>get_gap[copy]});
choice!(FacetScales {Fixed=>"fixed",FreeX=>"free_x",FreeY=>"free_y",Free=>"free"});

impl Codec for CategoricalColorMap {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        for (key, color) in self.entries() {
            fields.insert(key, color.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("categorical color map must be a table"))?;
        Self::new(
            fields
                .iter()
                .map(|(key, value)| Ok((key.to_owned(), Codec::decode(value, None)?)))
                .collect::<Result<Vec<_>>>()?,
        )
    }
}
impl Codec for CategoricalColorScale {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        if let Some(palette) = self.palette() {
            fields.insert("palette", palette.encode());
        } else if let Some(map) = self.map() {
            fields.insert("map", map.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["palette", "map"])?;
        if fields.len() != 1 {
            return Err(invalid("categorical scale requires a palette or a map"));
        }
        if fields.contains_key("palette") {
            field(fields, "palette", None).map(Self::from_palette)
        } else {
            field(fields, "map", None).map(Self::from_map)
        }
    }
}
impl Codec for ColorDomain {
    fn encode(&self) -> Value {
        vec![self.minimum(), self.maximum()].encode()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let pair = Vec::<f64>::decode(item, None)?;
        let [minimum, maximum] = pair.as_slice() else {
            return Err(invalid("color domain requires two endpoints"));
        };
        Self::exact(*minimum, *maximum)
    }
}
impl Codec for ContinuousColorScale {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match self.kind() {
            ContinuousScaleKind::Sequential => {
                fields.insert("kind", Value::from("sequential"));
                if let Some(gradient) = self.get_sequential_gradient() {
                    fields.insert("gradient", gradient.encode());
                }
            }
            ContinuousScaleKind::Diverging => {
                fields.insert("kind", Value::from("diverging"));
                fields.insert(
                    "center",
                    self.get_center().expect("diverging center").encode(),
                );
                if let Some(gradient) = self.get_diverging_gradient() {
                    fields.insert("gradient", gradient.encode());
                }
            }
        }
        if let Some(domain) = self.get_domain() {
            fields.insert("domain", domain.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["kind", "center", "gradient", "domain"])?;
        let domain = field(fields, "domain", Some(None))?;
        match field::<String>(fields, "kind", None)?.as_str() {
            "sequential" => {
                table(item, &["kind", "gradient", "domain"])?;
                Self::sequential(field(fields, "gradient", Some(None))?, domain)
            }
            "diverging" => Self::diverging(
                field(fields, "center", None)?,
                field(fields, "gradient", Some(None))?,
                domain,
            ),
            _ => Err(invalid("unknown continuous color scale")),
        }
    }
}
impl Codec for InteractionStyle {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("group", Value::from(self.group()));
        fields.insert("point_shape", self.get_point_shape().encode());
        fields.insert("line_pattern", self.get_line_pattern().encode());
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(item, &["group", "point_shape", "line_pattern"])?;
        Self::new(field::<String>(fields, "group", None)?)?
            .point_shape(field(
                fields,
                "point_shape",
                Some(crate::style::PointShape::default()),
            )?)?
            .line_pattern(field(
                fields,
                "line_pattern",
                Some(crate::style::LinePattern::default()),
            )?)
    }
}

fn point_pair(item: &Item) -> Result<(f64, f64)> {
    let values = Vec::<f64>::decode(item, None)?;
    let [x, y] = values.as_slice() else {
        return Err(invalid("point requires two coordinates"));
    };
    Ok((*x, *y))
}
impl Codec for GuideSpec {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        match *self.geometry() {
            GuideGeometry::Horizontal { y } => fields.insert("horizontal", y.encode()),
            GuideGeometry::Vertical { x } => fields.insert("vertical", x.encode()),
            GuideGeometry::Segment { start, end } => {
                let mut segment = InlineTable::new();
                segment.insert("start", vec![start.0, start.1].encode());
                segment.insert("end", vec![end.0, end.1].encode());
                fields.insert("segment", segment.into())
            }
        };
        if let Some(color) = self.get_color() {
            fields.insert("color", color.encode());
        }
        if let Some(width) = self.get_width() {
            fields.insert("width", width.encode());
        }
        if let Some(pattern) = self.get_pattern() {
            fields.insert("pattern", pattern.encode());
        }
        fields.into()
    }
    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = table(
            item,
            &[
                "horizontal",
                "vertical",
                "segment",
                "color",
                "width",
                "pattern",
            ],
        )?;
        let geometry = ["horizontal", "vertical", "segment"]
            .into_iter()
            .filter(|name| fields.contains_key(name))
            .collect::<Vec<_>>();
        let [geometry] = geometry.as_slice() else {
            return Err(invalid("guide requires exactly one geometry"));
        };
        let mut value = match *geometry {
            "horizontal" => Self::horizontal(field(fields, "horizontal", None)?),
            "vertical" => Self::vertical(field(fields, "vertical", None)?),
            "segment" => {
                let segment = table(
                    fields.get("segment").expect("validated geometry"),
                    &["start", "end"],
                )?;
                let (x, y) = point_pair(
                    segment
                        .get("start")
                        .ok_or_else(|| invalid("missing segment start"))?,
                )?;
                let (u, v) = point_pair(
                    segment
                        .get("end")
                        .ok_or_else(|| invalid("missing segment end"))?,
                )?;
                Self::segment(x, y, u, v)
            }
            _ => unreachable!("guide geometry"),
        };
        if let Some(color) = fields.get("color") {
            value = value.color(Codec::decode(color, None)?);
        }
        if let Some(width) = fields.get("width") {
            value = value.width(Codec::decode(width, None)?)?;
        }
        if let Some(pattern) = fields.get("pattern") {
            value = value.pattern(Codec::decode(pattern, None)?);
        }
        Ok(value)
    }
}

pub(super) type Supply<T> = Box<dyn FnOnce(&mut Resolver<'_>) -> Result<T>>;

fn read_facet(
    item: &Item,
    path: &str,
    mode: Option<CollectionMode>,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<FacetSpec>> {
    let group = Group::new(
        item,
        &["row", "column", "wrap", "columns", "scales"],
        format!("{path}.facet"),
        format!("{path}.{}", if mode.is_some() { "cells" } else { "rows" }),
        fallback,
        requirements,
    )?;
    let mut group = if mode.is_some() {
        group
            .rectangular(path)
            .with_generated_columns(mode != Some(CollectionMode::Grid))
    } else {
        group
    };
    let row = CategoryRequest::optional(&mut group, "row")?;
    let column = CategoryRequest::optional(&mut group, "column")?;
    let wrap = CategoryRequest::optional(&mut group, "wrap")?;
    let scales = field(group.fields, "scales", Some(FacetScales::Fixed))?;
    let columns: Option<usize> = field(group.fields, "columns", Some(None))?;
    match (row, column, wrap, columns) {
        (Some(row), None, None, None) => Ok(Box::new(move |r| {
            Ok(FacetSpec::row(row.category(r)?).scales(scales))
        })),
        (None, Some(column), None, None) => Ok(Box::new(move |r| {
            Ok(FacetSpec::column(column.category(r)?).scales(scales))
        })),
        (Some(row), Some(column), None, None) => Ok(Box::new(move |r| {
            Ok(FacetSpec::grid(row.category(r)?, column.category(r)?)?.scales(scales))
        })),
        (None, None, Some(wrap), Some(columns)) if columns > 0 => Ok(Box::new(move |r| {
            Ok(FacetSpec::wrap(wrap.category(r)?, columns)?.scales(scales))
        })),
        _ => Err(invalid(
            "facet requires row, column, both, or wrap with positive columns",
        )),
    }
}

fn capture_facet(facet: &FacetSpec, capture: &mut Capture, path: &str) -> Result<Value> {
    let mut fields = InlineTable::new();
    for (name, values) in [
        ("row", facet.row_values()),
        ("column", facet.column_values()),
        ("wrap", facet.wrap_values()),
    ] {
        if let Some(values) = values {
            fields.insert(
                name,
                capture.category(values, &format!("facet_{name}"), &format!("{path}.{name}"))?,
            );
        }
    }
    if let Some(columns) = facet.wrap_columns() {
        fields.insert("columns", columns.encode());
    }
    fields.insert("scales", facet.scale_policy().encode());
    Ok(fields.into())
}

fn read_histogram_composite(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<HistogramComposite>> {
    if let Some(mode) = item.as_str() {
        let value = match mode {
            "histogram_only" => HistogramComposite::HistogramOnly,
            "internal" => HistogramComposite::KdeAndRug(HistogramKde::Internal),
            _ => return Err(invalid("unknown histogram composite")),
        };
        return Ok(Box::new(move |_| Ok(value)));
    }
    let mut group = Group::new(
        item,
        &["x", "y"],
        path,
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let x = group.required("x", Numeric)?;
    let y = group.required("y", Numeric)?;
    Ok(Box::new(move |r| {
        Ok(HistogramComposite::KdeAndRug(HistogramKde::Precomputed {
            x: x.numeric(r)?,
            y: y.numeric(r)?,
        }))
    }))
}

fn capture_histogram_composite(
    value: &HistogramComposite,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    match value {
        HistogramComposite::HistogramOnly => Ok("histogram_only".into()),
        HistogramComposite::KdeAndRug(HistogramKde::Internal) => Ok("internal".into()),
        HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y }) => {
            capture.table_group("kde", |capture| {
                let mut fields = InlineTable::new();
                fields.insert("x", capture.numeric(x, "kde_x", &format!("{path}.x"))?);
                fields.insert("y", capture.numeric(y, "kde_y", &format!("{path}.y"))?);
                Ok(fields.into())
            })
        }
    }
}

fn read_point_layer(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<PointLayer>> {
    let mut group = Group::new(
        item,
        &[
            "x",
            "y",
            "labels",
            "color",
            "radius",
            "alpha",
            "legend_label",
            "label_text_layout",
        ],
        path,
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let x = group.required("x", Numeric)?;
    let y = group.required("y", Numeric)?;
    let labels = group.optional("labels", Category)?;
    let color = field(group.fields, "color", Some(None))?;
    let radius = field(group.fields, "radius", Some(None))?;
    let alpha = field(group.fields, "alpha", Some(None))?;
    let legend: Option<Text> = field(group.fields, "legend_label", Some(None))?;
    if let Some(text) = &legend {
        text.required_source("point layer legend label")?;
    }
    let layout = field(group.fields, "label_text_layout", Some(None))?;
    Ok(Box::new(move |r| {
        let mut layer = PointLayer::new(x.numeric(r)?, y.numeric(r)?);
        if let Some(labels) = labels {
            layer = layer.labels(labels.category(r)?);
        }
        if let Some(color) = color {
            layer = layer.color(color);
        }
        if let Some(radius) = radius {
            layer = layer.radius(radius)?;
        }
        if let Some(alpha) = alpha {
            layer = layer.alpha(alpha)?;
        }
        if let Some(legend) = legend {
            layer = layer.legend_label(legend);
        }
        if let Some(layout) = layout {
            layer = layer.label_text_layout(layout);
        }
        Ok(layer)
    }))
}

fn capture_point_layer(layer: &PointLayer, capture: &mut Capture, path: &str) -> Result<Value> {
    capture.table_group("points", |capture| {
        let mut fields = InlineTable::new();
        fields.insert(
            "x",
            capture.numeric(layer.x_values(), "points_x", &format!("{path}.x"))?,
        );
        fields.insert(
            "y",
            capture.numeric(layer.y_values(), "points_y", &format!("{path}.y"))?,
        );
        if let Some(labels) = layer.label_values() {
            fields.insert(
                "labels",
                capture.category(labels, "point_labels", &format!("{path}.labels"))?,
            );
        }
        if let Some(color) = layer.get_color() {
            fields.insert("color", color.encode());
        }
        if let Some(radius) = layer.get_radius() {
            fields.insert("radius", radius.encode());
        }
        if let Some(alpha) = layer.get_alpha() {
            fields.insert("alpha", alpha.encode());
        }
        if let Some(legend) = layer.legend_content() {
            fields.insert("legend_label", legend.encode());
        }
        if let Some(layout) = &layer.label_layout {
            fields.insert("label_text_layout", layout.encode());
        }
        Ok(fields.into())
    })
}

fn read_bar_point_layer(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<BarPointLayer>> {
    let mut group = Group::new(
        item,
        &["category", "value", "series", "color", "radius"],
        path,
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let category = group.required("category", Category)?;
    let value = group.required("value", Numeric)?;
    let series = group.optional("series", Category)?;
    let color = field(group.fields, "color", Some(None))?;
    let radius = field(group.fields, "radius", Some(None))?;
    Ok(Box::new(move |r| {
        let mut layer = BarPointLayer::new(category.category(r)?, value.numeric(r)?);
        if let Some(series) = series {
            layer = layer.series(series.category(r)?);
        }
        if let Some(color) = color {
            layer = layer.color(color);
        }
        if let Some(radius) = radius {
            layer = layer.radius(radius)?;
        }
        Ok(layer)
    }))
}

fn capture_bar_point_layer(
    layer: &BarPointLayer,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    capture.table_group("points", |capture| {
        let mut fields = InlineTable::new();
        fields.insert(
            "category",
            capture.category(
                layer.category_values(),
                "points_category",
                &format!("{path}.category"),
            )?,
        );
        fields.insert(
            "value",
            capture.numeric(layer.values(), "points_value", &format!("{path}.value"))?,
        );
        if let Some(series) = layer.series_values() {
            fields.insert(
                "series",
                capture.category(series, "points_series", &format!("{path}.series"))?,
            );
        }
        if let Some(color) = layer.get_color() {
            fields.insert("color", color.encode());
        }
        if let Some(radius) = layer.get_radius() {
            fields.insert("radius", radius.encode());
        }
        Ok(fields.into())
    })
}

choice!(EstimateStatus {Estimated=>"estimated",NotEstimable=>"not_estimable"});

fn read_status(
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<EstimateStatusBinding>> {
    let mut group = Group::new(
        item,
        &["kind", "values", "mapping"],
        format!("{path}.estimate_status"),
        format!("{path}.rows"),
        fallback,
        requirements,
    )?;
    let kind = field::<String>(group.fields, "kind", None)?;
    match kind.as_str() {
        "direct" => {
            table(item, &["binding", "kind", "values"])?;
            let values = group.required("values", BindingValueType::EstimateStatus)?;
            Ok(Box::new(move |r| {
                EstimateStatusBinding::from_status_names(&values.category(r)?)
            }))
        }
        "boolean" => {
            table(item, &["binding", "kind", "values"])?;
            let values = group.required("values", BindingValueType::Boolean)?;
            Ok(Box::new(move |r| {
                EstimateStatusBinding::boolean(values.boolean(r)?)
            }))
        }
        "category" => {
            let values = group.required("values", Category)?;
            let mapping = group
                .fields
                .get("mapping")
                .ok_or_else(|| invalid("status category mapping is required"))?;
            let mapping = array_items(mapping)?
                .map(|item| {
                    let fields = table(item, &["key", "status"])?;
                    Ok((
                        field::<String>(fields, "key", None)?,
                        field::<EstimateStatus>(fields, "status", None)?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Box::new(move |r| {
                EstimateStatusBinding::categorical(values.category(r)?, mapping)
            }))
        }
        _ => Err(invalid("unknown estimate status source")),
    }
}

fn capture_status(
    value: &EstimateStatusBinding,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    let field = format!("{path}.estimate_status.values");
    if let Some(values) = value.get_boolean() {
        fields.insert("kind", "boolean".into());
        fields.insert(
            "values",
            capture.boolean(values, "estimate_status", &field)?,
        );
    } else if let Some((values, mapping)) = value.get_categorical() {
        fields.insert("kind", "category".into());
        fields.insert(
            "values",
            capture.category(values, "estimate_status", &field)?,
        );
        let mapping: toml_edit::Array = mapping
            .iter()
            .map(|(key, status)| {
                let mut fields = InlineTable::new();
                fields.insert("key", key.encode());
                fields.insert("status", status.encode());
                Value::from(fields)
            })
            .collect();
        fields.insert("mapping", mapping.into());
    } else {
        fields.insert("kind", "direct".into());
        fields.insert("values", capture.statuses(value, &field)?);
    }
    Ok(fields.into())
}

fn read_alpha(
    fields: &dyn TableLike,
    path: &str,
    mode: Option<CollectionMode>,
    main_binding: Option<&str>,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<
    Vec<(
        crate::alpha::AlphaTarget,
        Supply<crate::scales::AlphaEncoding>,
    )>,
> {
    let observation_domain = if fields.get("kind").and_then(Item::as_str) == Some("raincloud")
        && fields
            .get("input")
            .and_then(|input| input.get("geometry"))
            .is_some()
    {
        format!("{path}.input.geometry.points.rows")
    } else {
        format!("{path}.{}", if mode.is_some() { "cells" } else { "rows" })
    };
    let mut alpha = Vec::new();
    for (name, target) in super::opacity::TARGETS {
        if let Some(item) = fields.get(name) {
            alpha.push((
                target,
                super::opacity::read(
                    item,
                    &format!("{path}.{name}"),
                    &observation_domain,
                    mode.map(|mode| (path, mode)),
                    main_binding,
                    fallback,
                    requirements,
                )?,
            ));
        }
    }
    Ok(alpha)
}

pub(super) fn read(
    kind: crate::spec::PlotKind,
    mode: Option<CollectionMode>,
    fields: &dyn TableLike,
    path: &str,
    main_binding: Option<&str>,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<ConfigurePlot> {
    let alpha = read_alpha(fields, path, mode, main_binding, fallback, requirements)?;
    let significance = fields
        .get("significance")
        .map(|item| {
            super::significance::read(
                kind,
                item,
                &format!("{path}.significance"),
                fallback,
                requirements,
            )
        })
        .transpose()?;
    let categorical = field(fields, "categorical_color_scale", Some(None))?;
    let continuous = field(fields, "continuous_color_scale", Some(None))?;
    let significance_style = field(fields, "significance_mark_style", Some(None))?;
    let interaction = field(fields, "interaction_styles", Some(None))?;
    let guides = field(fields, "guides", Some(Vec::new()))?;
    let facet = fields
        .get("facet")
        .map(|item| read_facet(item, path, mode, main_binding, requirements))
        .transpose()?;
    let histogram = fields
        .get("histogram_composite")
        .map(|item| {
            read_histogram_composite(
                item,
                &format!("{path}.histogram_composite"),
                fallback,
                requirements,
            )
        })
        .transpose()?;
    let status = fields
        .get("estimate_status")
        .map(|item| read_status(item, path, main_binding, requirements))
        .transpose()?;
    let mut points = Vec::new();
    if let Some(items) = fields.get("point_layers") {
        for (index, item) in array_items(items)?.enumerate() {
            points.push(read_point_layer(
                item,
                &format!("{path}.point_layers[{index}]"),
                fallback,
                requirements,
            )?);
        }
    }
    let mut bar_points = Vec::new();
    if let Some(items) = fields.get("bar_point_layers") {
        for (index, item) in array_items(items)?.enumerate() {
            bar_points.push(read_bar_point_layer(
                item,
                &format!("{path}.bar_point_layers[{index}]"),
                fallback,
                requirements,
            )?);
        }
    }
    Ok(Box::new(move |description, resolver| {
        description.significance_mark_style = significance_style;
        let payload = description.payload_mut();
        payload.categorical_color_scale = categorical;
        payload.continuous_color_scale = continuous;
        payload.interaction_styles = interaction;
        payload.guides = guides;
        if let Some(significance) = significance {
            payload.significance = significance(resolver)?;
        }
        for (target, build) in alpha {
            payload.alpha.set(target, build(resolver)?);
        }
        payload.facet = facet.map(|build| build(resolver)).transpose()?;
        payload.estimate_status = status.map(|build| build(resolver)).transpose()?;
        if let Some(histogram) = histogram {
            payload.histogram_composite = Arc::new(histogram(resolver)?);
        }
        payload.point_layers = points
            .into_iter()
            .map(|build| build(resolver))
            .collect::<Result<_>>()?;
        payload.bar_point_layers = bar_points
            .into_iter()
            .map(|build| build(resolver))
            .collect::<Result<_>>()?;
        Ok(())
    }))
}

pub(super) fn capture(
    description: &PlotDescription,
    capture: &mut Capture,
    path: &str,
    fields: &mut InlineTable,
) -> Result<()> {
    let payload = &description.payload;
    if !payload.significance.is_empty() {
        fields.insert(
            "significance",
            super::significance::capture(
                &payload.significance,
                capture,
                &format!("{path}.significance"),
            )?,
        );
    }
    for (name, target) in super::opacity::TARGETS {
        let encoding = payload.alpha.get(target);
        if !encoding.is_theme() {
            fields.insert(
                name,
                super::opacity::capture(encoding, capture, name, &format!("{path}.{name}"))
                    .map_err(|error| error.with_prefix(name))?,
            );
        }
    }
    if let Some(value) = &description.significance_mark_style {
        fields.insert("significance_mark_style", value.encode());
    }
    if let Some(value) = &payload.categorical_color_scale {
        fields.insert("categorical_color_scale", value.encode());
    }
    if let Some(value) = &payload.continuous_color_scale {
        fields.insert("continuous_color_scale", value.encode());
    }
    if let Some(value) = &payload.interaction_styles {
        fields.insert("interaction_styles", value.encode());
    }
    if !payload.guides.is_empty() {
        fields.insert("guides", payload.guides.encode());
    }
    if let Some(facet) = &payload.facet {
        fields.insert(
            "facet",
            capture_facet(facet, capture, &format!("{path}.facet"))?,
        );
    }
    if payload.histogram_composite.is_enabled() {
        fields.insert(
            "histogram_composite",
            capture_histogram_composite(
                &payload.histogram_composite,
                capture,
                &format!("{path}.histogram_composite"),
            )?,
        );
    }
    if let Some(value) = &payload.estimate_status {
        fields.insert("estimate_status", capture_status(value, capture, path)?);
    }
    if !payload.point_layers.is_empty() {
        let values = payload
            .point_layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                capture_point_layer(layer, capture, &format!("{path}.point_layers[{index}]"))
            })
            .collect::<Result<toml_edit::Array>>()?;
        fields.insert("point_layers", values.into());
    }
    if !payload.bar_point_layers.is_empty() {
        let values = payload
            .bar_point_layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                capture_bar_point_layer(
                    layer,
                    capture,
                    &format!("{path}.bar_point_layers[{index}]"),
                )
            })
            .collect::<Result<toml_edit::Array>>()?;
        fields.insert("bar_point_layers", values.into());
    }
    Ok(())
}
