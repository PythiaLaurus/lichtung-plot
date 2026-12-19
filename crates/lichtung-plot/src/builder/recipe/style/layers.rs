//! Visual requests of actual ordered layer and annotation slots.

use toml_edit::{InlineTable, Item, TableLike, Value};

use crate::{
    elements::{BarPointLayer, GuideGeometry, GuideSpec, PointLayer},
    recipe::{
        codec::{array_items, field, invalid, Codec, Encode, TryEncode},
        style::prose,
    },
    spec::{PlotTextAnnotation, WaterfallLabels},
    Color, Result,
};

use crate::recipe::schema::{self as grammar, Schema};

use super::super::point_labels;
use super::{null_rows, PlotDescription, ProseStyle, StyleEdit};

pub(in crate::builder::recipe) const STYLE_GUIDE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| {
        grammar::choices(&[
            "horizontal",
            "vertical",
            "segment",
            "line",
            "x_band",
            "y_band",
        ])
    }),
    grammar::optional::<Option<Color>>("color"),
    grammar::optional::<Option<f32>>("width"),
    grammar::optional::<Option<crate::style::LinePattern>>("pattern"),
    grammar::optional::<Option<Color>>("fill"),
    grammar::optional::<Option<f64>>("alpha"),
];

const STYLE_POINT: &[grammar::Field] = &[
    grammar::optional::<Option<Color>>("color"),
    grammar::optional::<Option<u32>>("radius"),
    grammar::optional::<Option<f64>>("alpha"),
    LEGEND_LABEL,
    LABEL_LAYOUT,
    LABELS_AT,
];

const LEGEND_LABEL: grammar::Field = grammar::optional::<ProseStyle>("legend_label");
const LABEL_LAYOUT: grammar::Field =
    grammar::custom("label_text_layout", false, prose::optional_layout_schema);
const LABELS_AT: grammar::Field = grammar::custom("labels_at", false, point_labels::style_schema);
pub(super) const POINT_TEXT: &[grammar::Field] = &[LEGEND_LABEL, LABEL_LAYOUT, LABELS_AT];

const STYLE_BAR_POINT: &[grammar::Field] = &[
    grammar::optional::<Option<Color>>("color"),
    grammar::optional::<Option<u32>>("radius"),
];

const TOTAL_ROLES: [&str; 2] = ["base", "terminal"];
const STYLE_WATERFALL: &[grammar::Field] = &[
    grammar::optional::<ProseStyle>("base"),
    grammar::optional::<ProseStyle>("terminal"),
];

pub(super) fn schema(ctx: &mut Schema, name: &str) -> Option<serde_json::Value> {
    Some(match name {
        "guides" => grammar::array(grammar::record(ctx, STYLE_GUIDE)),
        "point_layers" => grammar::array(grammar::record(ctx, STYLE_POINT)),
        "bar_point_layers" => grammar::array(grammar::record(ctx, STYLE_BAR_POINT)),
        "panel_text_annotations" | "panel_tags" => grammar::array(ctx.reference::<ProseStyle>()),
        null_rows::FIELD => null_rows::schema(ctx),
        "waterfall_labels" => grammar::record(ctx, STYLE_WATERFALL),
        _ => return None,
    })
}

pub(super) fn ordered<T>(
    fields: &dyn TableLike,
    name: &str,
    mut read: impl FnMut(&Item) -> Result<T>,
) -> Result<Vec<T>> {
    fields.get(name).map_or_else(
        || Ok(Vec::new()),
        |item| {
            array_items(item)
                .map_err(|e| e.with_prefix(name))?
                .enumerate()
                .map(|(i, item)| read(item).map_err(|e| e.with_prefix(&format!("{name}[{i}]"))))
                .collect()
        },
    )
}

fn put_array<T>(
    fields: &mut InlineTable,
    name: &str,
    values: &[T],
    capture: impl FnMut(&T) -> Value,
) {
    if !values.is_empty() {
        fields.insert(name, Value::Array(values.iter().map(capture).collect()));
    }
}

fn guide_kind(guide: &GuideSpec) -> &'static str {
    match guide.geometry() {
        GuideGeometry::Horizontal { .. } => "horizontal",
        GuideGeometry::Vertical { .. } => "vertical",
        GuideGeometry::Segment { .. } => "segment",
        GuideGeometry::Infinite { .. } => "line",
        GuideGeometry::XBand { .. } => "x_band",
        GuideGeometry::YBand { .. } => "y_band",
    }
}

pub(in crate::builder::recipe) struct GuideAppearance {
    kind: String,
    color: Option<Color>,
    width: Option<f32>,
    pattern: Option<crate::style::LinePattern>,
    fill: Option<Color>,
    alpha: Option<f64>,
}
impl GuideAppearance {
    pub(in crate::builder::recipe) fn read(item: &Item) -> Result<Self> {
        let fields = grammar::record_fields(item, STYLE_GUIDE)?;
        let kind: String = field(fields, "kind", None)?;
        if !matches!(
            kind.as_str(),
            "horizontal" | "vertical" | "segment" | "line" | "x_band" | "y_band"
        ) {
            return Err(invalid("unknown guide style role"));
        }
        let width = field(fields, "width", Some(None))?;
        if let Some(width) = width {
            crate::layers::validate_guide_width(width)?;
        }
        let alpha = field::<Option<f64>>(fields, "alpha", Some(None))?
            .map(crate::alpha::validated_alpha)
            .transpose()?;
        Ok(Self {
            kind,
            color: field(fields, "color", Some(None))?,
            width,
            pattern: field(fields, "pattern", Some(None))?,
            fill: field(fields, "fill", Some(None))?,
            alpha,
        })
    }
    pub(in crate::builder::recipe) fn capture(guide: &GuideSpec) -> Result<Value> {
        let mut fields = InlineTable::new();
        fields.insert("kind", guide_kind(guide).into());
        optional(&mut fields, "color", guide.get_color().as_ref());
        optional(&mut fields, "width", guide.get_width().as_ref());
        if let Some(pattern) = guide.get_pattern() {
            fields.insert("pattern", pattern.encode_field(None, "pattern")?);
        }
        optional(&mut fields, "fill", guide.get_fill().as_ref());
        optional(&mut fields, "alpha", guide.get_alpha().as_ref());
        Ok(fields.into())
    }
    pub(in crate::builder::recipe) fn apply(self, guide: &mut GuideSpec) -> Result<()> {
        if self.kind != guide_kind(guide) {
            return Err(invalid(
                "guide style requires the same actual geometry role",
            ));
        }
        guide.replace_visual(self.color, self.width, self.pattern, self.fill, self.alpha);
        Ok(())
    }
}

fn optional<T: Encode>(fields: &mut InlineTable, key: &str, value: Option<&T>) {
    if let Some(value) = value {
        fields.insert(key, value.encode());
    }
}

pub(super) struct PointText {
    legend: ProseStyle,
    labels: Option<crate::elements::PointLabels>,
    layout: Option<crate::text::TextLayout>,
}

impl PointText {
    pub(super) fn read(fields: &dyn TableLike) -> Result<Self> {
        let layout = field(fields, "label_text_layout", Some(None))?;
        prose::check_layout(layout.as_ref(), "label_text_layout")?;
        Ok(Self {
            legend: ProseStyle::read(fields, "legend_label")?,
            labels: point_labels::read_style(fields)?,
            layout,
        })
    }

    pub(super) fn capture(layer: &PointLayer, fields: &mut InlineTable) -> Result<()> {
        ProseStyle::insert(fields, "legend_label", &layer.legend_label)?;
        if let Some(options) = layer.get_point_labels() {
            point_labels::capture_style(fields, options)?;
        }
        if let Some(layout) = &layer.label_layout {
            fields.insert(
                "label_text_layout",
                prose::visual_layout(layout).encode_field(None, "label_text_layout")?,
            );
        }
        Ok(())
    }

    pub(super) fn project(item: &Item, fields: &mut InlineTable) -> Result<()> {
        let source = item
            .as_table_like()
            .ok_or_else(|| invalid("expected a point layer"))?;
        crate::recipe::style::project_text(source, fields, &["legend_label"])?;
        point_labels::project_style(item, fields)?;
        if let Some(layout) =
            field::<Option<crate::text::TextLayout>>(source, "label_text_layout", Some(None))?
        {
            fields.insert(
                "label_text_layout",
                prose::visual_layout(&layout).encode_field(None, "label_text_layout")?,
            );
        }
        Ok(())
    }

    pub(super) fn apply(self, layer: &mut PointLayer) -> Result<()> {
        if !self.legend.is_empty() && layer.legend_content().is_none() {
            return Err(invalid(
                "legend_label: point layer has no target legend-label role",
            ));
        }
        if self.layout.is_some()
            && layer.literal_labels().is_none()
            && layer.bound_labels().is_none()
        {
            return Err(invalid(
                "label_text_layout: point layer has no target observation-label role",
            ));
        }
        if let Some(style) = self.labels {
            let fallback = layer.label_layout.clone();
            point_labels::apply_style(style, layer.bound_labels_mut(), fallback.as_ref())?;
        }
        if !self.legend.is_empty() {
            self.legend.apply(&mut layer.legend_label, "legend_label")?;
        }
        if self.layout.is_some() {
            let mut layout = self.layout;
            prose::preserve_direction(&mut layout, layer.label_layout.as_ref(), None);
            layer.label_layout = layout;
        }
        Ok(())
    }
}

struct PointAppearance {
    color: Option<Color>,
    radius: Option<u32>,
    alpha: Option<f64>,
    text: PointText,
}
impl PointAppearance {
    fn read(item: &Item) -> Result<Self> {
        let fields = grammar::record_fields(item, STYLE_POINT)?;
        let radius = field(fields, "radius", Some(None))?;
        if let Some(radius) = radius {
            crate::layers::validate_point_radius("point-layer", radius)?;
        }
        let alpha = field::<Option<f64>>(fields, "alpha", Some(None))?
            .map(crate::alpha::validated_alpha)
            .transpose()?;
        Ok(Self {
            color: field(fields, "color", Some(None))?,
            radius,
            alpha,
            text: PointText::read(fields)?,
        })
    }
    fn capture(layer: &PointLayer) -> Result<Value> {
        let mut fields = InlineTable::new();
        optional(&mut fields, "color", layer.get_color().as_ref());
        optional(&mut fields, "radius", layer.get_radius().as_ref());
        optional(&mut fields, "alpha", layer.get_alpha().as_ref());
        PointText::capture(layer, &mut fields)?;
        Ok(fields.into())
    }
    fn apply(self, layer: &mut PointLayer) -> Result<()> {
        self.text.apply(layer)?;
        layer.color = self.color;
        layer.radius = self.radius;
        layer.alpha = self.alpha;
        Ok(())
    }
}

struct BarPointAppearance {
    color: Option<Color>,
    radius: Option<u32>,
}
impl BarPointAppearance {
    fn read(item: &Item) -> Result<Self> {
        let fields = grammar::record_fields(item, STYLE_BAR_POINT)?;
        let radius = field(fields, "radius", Some(None))?;
        if let Some(radius) = radius {
            crate::layers::validate_point_radius("bar-point-layer", radius)?;
        }
        Ok(Self {
            color: field(fields, "color", Some(None))?,
            radius,
        })
    }
    fn capture(layer: &BarPointLayer) -> Value {
        let mut fields = InlineTable::new();
        optional(&mut fields, "color", layer.get_color().as_ref());
        optional(&mut fields, "radius", layer.get_radius().as_ref());
        fields.into()
    }
    fn apply(self, layer: &mut BarPointLayer) {
        layer.replace_visual(self.color, self.radius);
    }
}

fn apply_ordered<P, T>(
    role: &str,
    patches: Vec<P>,
    targets: &mut [T],
    apply: impl Fn(P, &mut T) -> Result<()>,
) -> Result<()> {
    if patches.len() > targets.len() {
        return Err(invalid(format!(
            "{role}[{}]: target lacks an authored style slot",
            targets.len()
        )));
    }
    for (index, (patch, target)) in patches.into_iter().zip(targets).enumerate() {
        apply(patch, target).map_err(|error| error.with_prefix(&format!("{role}[{index}]")))?;
    }
    Ok(())
}

const NOTE_ROLES: [(&str, bool); 2] = [("panel_text_annotations", false), ("panel_tags", true)];

fn capture_notes<'a>(
    field: &str,
    notes: impl Iterator<Item = &'a crate::Text>,
    fields: &mut InlineTable,
) -> Result<()> {
    let mut slots = toml_edit::Array::new();
    for (index, note) in notes.enumerate() {
        let style =
            ProseStyle::capture(note).map_err(|e| e.with_prefix(&format!("{field}[{index}]")))?;
        if style.is_empty() {
            continue;
        }
        // Keep the declaration slot without copying its TextPosition.
        while slots.len() < index {
            slots.push(Value::from(InlineTable::new()));
        }
        slots.push(style.try_encode(None)?);
    }
    if !slots.is_empty() {
        fields.insert(field, slots.into());
    }
    Ok(())
}

fn capture_waterfall(labels: &WaterfallLabels, fields: &mut InlineTable) -> Result<()> {
    let mut style = InlineTable::new();
    for (role, name) in TOTAL_ROLES.into_iter().zip(labels.contents()) {
        ProseStyle::insert(&mut style, role, name)
            .map_err(|e| e.with_prefix("waterfall_labels"))?;
    }
    if !style.is_empty() {
        fields.insert("waterfall_labels", style.into());
    }
    Ok(())
}

fn read_waterfall(fields: &dyn TableLike) -> Result<Option<[ProseStyle; 2]>> {
    fields
        .get("waterfall_labels")
        .map(|item| {
            let fields = grammar::record_fields(item, STYLE_WATERFALL)?;
            Ok([
                ProseStyle::read(fields, "base")?,
                ProseStyle::read(fields, "terminal")?,
            ])
        })
        .transpose()
        .map_err(|e: crate::Error| e.with_prefix("waterfall_labels"))
}

fn apply_waterfall(styles: [ProseStyle; 2], plot: &mut PlotDescription) -> Result<()> {
    let Some(index) = styles.iter().position(|style| !style.is_empty()) else {
        return Ok(());
    };
    let payload = plot.payload_mut();
    let labels = payload
        .waterfall_labels
        .as_mut()
        .filter(|_| payload.primary_present)
        .ok_or_else(|| {
            invalid(format!(
                "waterfall_labels.{}: missing target total names",
                TOTAL_ROLES[index]
            ))
        })?;
    for ((role, style), name) in TOTAL_ROLES
        .into_iter()
        .zip(styles)
        .zip(labels.contents_mut())
    {
        if !style.is_empty() {
            style.apply_with_fallback(
                name,
                &format!("waterfall_labels.{role}"),
                payload.text_layouts.total.as_ref(),
            )?;
        }
    }
    Ok(())
}

pub(super) fn capture(description: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    let payload = &description.payload;
    let guides: toml_edit::Array = description
        .guides()
        .map(GuideAppearance::capture)
        .collect::<Result<_>>()?;
    if !guides.is_empty() {
        fields.insert("guides", guides.into());
    }
    if !payload.point_layers.is_empty() {
        let points = payload
            .point_layers
            .iter()
            .enumerate()
            .map(|(i, p)| {
                PointAppearance::capture(p)
                    .map_err(|e| e.with_prefix(&format!("point_layers[{i}]")))
            })
            .collect::<Result<toml_edit::Array>>()?;
        fields.insert("point_layers", points.into());
    }
    put_array(
        fields,
        "bar_point_layers",
        &payload.bar_point_layers,
        BarPointAppearance::capture,
    );
    for (field, tag) in NOTE_ROLES {
        capture_notes(
            field,
            payload.added_layers.iter().filter_map(|entry| {
                let note = entry.as_authored()?.panel_annotation()?;
                if (note.role() == crate::elements::ElementRole::PanelTag) != tag {
                    return None;
                }
                note.kind.declared_text()
            }),
            fields,
        )?;
    }
    if description.primary_present_spec() {
        null_rows::capture(&payload.heatmap_null_row_annotations, fields)?;
        if let Some(labels) = &payload.waterfall_labels {
            capture_waterfall(labels, fields)?;
        }
    }
    Ok(())
}

pub(super) fn read(fields: &dyn TableLike) -> Result<StyleEdit> {
    let guides = ordered(fields, "guides", GuideAppearance::read)?;
    let points = ordered(fields, "point_layers", PointAppearance::read)?;
    let bar_points = ordered(fields, "bar_point_layers", BarPointAppearance::read)?;
    let annotations = NOTE_ROLES
        .into_iter()
        .map(|(field, tag)| {
            Ok((
                field,
                tag,
                ordered(fields, field, |item| ProseStyle::decode(item, None))?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let rows = null_rows::NullRows::read(fields)?;
    let waterfall = read_waterfall(fields)?;
    Ok(Box::new(move |description| {
        let payload = description.payload_mut();
        let mut targets: Vec<_> = payload
            .added_layers
            .iter_mut()
            .filter_map(|entry| {
                let [element] = entry.as_authored_mut()?.elements.as_mut_slice() else {
                    return None;
                };
                match &mut element.kind {
                    crate::elements::ElementKind::Guide { guide } => Some(guide.as_mut()),
                    _ => None,
                }
            })
            .collect();
        apply_ordered("guides", guides, &mut targets, |patch, guide| {
            patch.apply(guide)
        })?;
        apply_ordered(
            "point_layers",
            points,
            &mut payload.point_layers,
            PointAppearance::apply,
        )?;
        apply_ordered(
            "bar_point_layers",
            bar_points,
            &mut payload.bar_point_layers,
            |style, target| {
                style.apply(target);
                Ok(())
            },
        )?;
        for (field, tag, styles) in annotations {
            if styles.is_empty() {
                continue;
            }
            let mut notes = payload.added_layers.iter_mut().filter_map(|entry| {
                let layer = entry.as_authored_mut()?;
                if (layer.panel_annotation()?.role() == crate::elements::ElementRole::PanelTag)
                    != tag
                {
                    return None;
                }
                layer.elements[0].kind.declared_text_mut()
            });
            for (index, style) in styles.into_iter().enumerate() {
                let target = notes.next().ok_or_else(|| {
                    invalid(format!(
                        "{field}[{index}]: target lacks an authored style slot"
                    ))
                })?;
                if !style.is_empty() {
                    style
                        .apply(target, "text")
                        .map_err(|error| error.with_prefix(&format!("{field}[{index}]")))?;
                }
            }
        }
        rows.apply(description)?;
        if let Some(styles) = waterfall {
            apply_waterfall(styles, description)?;
        }
        Ok(())
    }))
}

fn project_array(
    source: &dyn TableLike,
    target: &mut InlineTable,
    name: &str,
    mut read: impl FnMut(&Item) -> Result<Value>,
) -> Result<()> {
    if let Some(item) = source.get(name) {
        let array = array_items(item)?
            .enumerate()
            .map(|(i, item)| read(item).map_err(|e| e.with_prefix(&format!("{name}[{i}]"))))
            .collect::<Result<toml_edit::Array>>()?;
        if !array.is_empty() {
            target.insert(name, array.into());
        }
    }
    Ok(())
}

pub(super) fn project(source: &dyn TableLike, target: &mut InlineTable) -> Result<()> {
    use crate::recipe::style::copy_fields;
    // The style contract addresses guides in declaration order. Legacy
    // entries are installed after the restored layers, regardless of z-order.
    let mut guides = toml_edit::Array::new();
    if let Some(layers) = source.get("added_layers") {
        for layer in array_items(layers)? {
            let Some(elements) = layer.get("elements") else {
                continue;
            };
            let mut items = array_items(elements)?;
            let Some(el) = items.next() else { continue };
            if items.next().is_none() && el.get("kind").and_then(Item::as_str) == Some("guide") {
                let item = el
                    .get("guide")
                    .ok_or_else(|| invalid("missing guide declaration"))?;
                guides.push(GuideAppearance::capture(&GuideSpec::decode(item, None)?)?);
            }
        }
    }
    for guide in ordered(source, "guides", |item| GuideSpec::decode(item, None))? {
        guides.push(GuideAppearance::capture(&guide)?);
    }
    if !guides.is_empty() {
        target.insert("guides", guides.into());
    }
    project_array(source, target, "point_layers", |item| {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("expected a point layer"))?;
        let mut style = InlineTable::new();
        copy_fields(fields, &mut style, &["color", "radius", "alpha"])?;
        PointText::project(item, &mut style)?;
        Ok(style.into())
    })?;
    project_array(source, target, "bar_point_layers", |item| {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("expected a bar point layer"))?;
        let mut style = InlineTable::new();
        copy_fields(fields, &mut style, &["color", "radius"])?;
        Ok(style.into())
    })?;
    let notes = ordered(source, "panel_text_annotations", |item| {
        PlotTextAnnotation::decode(item, None)
    })?;
    let mut attached = Vec::new();
    if let Some(layers) = source.get("added_layers") {
        for layer in array_items(layers)? {
            if let Some(elements) = layer.get("elements") {
                for element in array_items(elements)? {
                    if element.get("text_position").is_some() {
                        let text = element
                            .get("text")
                            .ok_or_else(|| invalid("missing panel annotation text"))?;
                        attached.push((
                            element.get("kind").and_then(Item::as_str) == Some("panel_tag"),
                            crate::Text::decode(text, None)?,
                        ));
                    }
                }
            }
        }
    }
    for (field, tag) in NOTE_ROLES {
        capture_notes(
            field,
            attached
                .iter()
                .filter_map(|(is_tag, text)| (*is_tag == tag).then_some(text))
                .chain(
                    notes
                        .iter()
                        .filter(|n| n.is_panel_tag() == tag)
                        .map(PlotTextAnnotation::get_text),
                ),
            target,
        )?;
    }
    if source.get("primary_present").and_then(Item::as_bool) != Some(false) {
        null_rows::project(source, target)?;
        if let Some(labels) =
            field::<Option<WaterfallLabels>>(source, "waterfall_labels", Some(None))?
        {
            capture_waterfall(&labels, target)?;
        }
    }
    Ok(())
}

#[test]
fn annotation_style_requires_authored_totals_and_commits_only_unique_roles() -> Result<()> {
    use crate::{
        recipe::PlotRecipeScope, text::TextAlignment, CategoryValues, NumericValues, Plot, Text,
        TextRun, TextRunStyle, TextSyntax,
    };
    let plot = Plot::waterfall(
        CategoryValues::new("stage", ["A"])?,
        NumericValues::new("value", [1.]),
        10.,
    );
    let donor = plot.clone().total_labels(WaterfallLabels::new(
        Text::new("start").alignment(TextAlignment::End),
        Text::runs(vec![
            TextRun::Math("x".into()).style(TextRunStyle::default().underline(true))
        ]),
    )?);
    let style = donor.get_recipe_with_scope(PlotRecipeScope::Style)?;
    let missing = plot.clone().apply_style(&style).err().unwrap();
    assert!(
        missing.to_string().contains("waterfall_labels.base"),
        "{missing}"
    );

    let base = Text::from_markup("current $a$", TextSyntax::Mathtext)?.alt_text("initial");
    let xml = "<math><mi>b</mi></math>";
    let end = Text::from_markup(xml, TextSyntax::Mathml)?.alt_text("actual");
    let duplicate = Text::runs(vec![end.parts()[0].clone(), TextRun::Math("y".into())]);
    let original = WaterfallLabels::new(base.clone(), duplicate)?;
    let mut target = plot.clone().total_labels(original.clone());
    let error = super::apply_plot_recipe(&mut target, &style)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("waterfall_labels.terminal") && error.contains("ambiguous fragments.math"),
        "{error}"
    );
    assert_eq!(
        target.description().waterfall_labels_spec(),
        Some(&original)
    );
    assert!(target.get_theme().is_none());

    let applied = plot
        .total_labels(WaterfallLabels::new(base.clone(), end)?)
        .apply_style(&style)?;
    let [start, last] = applied
        .description()
        .waterfall_labels_spec()
        .unwrap()
        .contents();
    assert_eq!(start, &base.alignment(TextAlignment::End));
    assert_eq!(last.get_markup_source(), None);
    assert_eq!(last.get_alt_text(), Some("actual"));
    assert_eq!(last.parts()[0].get_source(), Some(xml));
    Ok(())
}
