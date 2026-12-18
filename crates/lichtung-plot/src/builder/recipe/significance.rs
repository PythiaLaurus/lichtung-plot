//! Significance result declarations, independent of the bar/estimate observations.

use std::sync::Arc;

use toml_edit::{InlineTable, Item, TableLike, Value};

use super::extras::Supply;
use crate::{
    data::{DataSourceInfo, RawKey},
    layout::{FacetBinding, FacetCell},
    recipe::{
        capture::{portable_key, Capture},
        codec::{array_items, field, invalid, table, Codec, Encode},
        declaration::{BindingRequirement, BindingValueType, Group},
    },
    significance::{
        significance_attached, significance_pairwise, Significance, SignificanceAnnotation,
        SignificanceBinding, SignificanceFacetInput, SignificanceLayout, SignificanceMark,
        SignificanceMarkInput, SignificanceOrder, SignificancePlacement, SignificanceTarget,
        SignificanceTargetInput,
    },
    Result,
};

use crate::recipe::schema::{self as grammar, Schema};

crate::recipe::codec::choice!(SignificancePlacement {
    Inside => "inside",
    Outside => "outside",
});

crate::recipe::codec::choice!(SignificanceOrder {
    Anchor => "anchor",
    SpanAscending => "span_ascending",
});

const LAYOUT_FIELDS: &[grammar::Field] = &[
    grammar::optional::<SignificancePlacement>("placement"),
    grammar::optional::<SignificanceOrder>("order"),
    grammar::optional::<bool>("hide_ns"),
    grammar::custom(
        "step_px",
        false,
        |_| serde_json::json!({"type":"number","minimum":0}),
    ),
    grammar::custom(
        "tick_height_px",
        false,
        |_| serde_json::json!({"type":"number","minimum":0}),
    ),
];

impl Encode for SignificanceLayout {
    fn encode(&self) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("placement", self.get_placement().encode());
        fields.insert("order", self.get_order().encode());
        fields.insert("hide_ns", self.get_hide_ns().encode());
        if let Some(value) = self.get_step_px() {
            fields.insert("step_px", value.encode());
        }
        if let Some(value) = self.get_tick_height_px() {
            fields.insert("tick_height_px", value.encode());
        }
        fields.into()
    }
}

impl Codec for SignificanceLayout {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::record(ctx, LAYOUT_FIELDS)
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let fields = grammar::record_fields(item, LAYOUT_FIELDS)?;
        let length = |key: &str| {
            fields
                .get(key)
                .map(|v| f64::decode(v, None).map_err(|e| e.with_prefix(key)))
                .transpose()
        };
        let layout = match field(fields, "placement", Some(SignificancePlacement::Inside))? {
            SignificancePlacement::Inside => Self::inside(),
            SignificancePlacement::Outside => Self::outside(),
        };
        layout
            .order(field(fields, "order", Some(SignificanceOrder::default()))?)
            .hide_ns(field(fields, "hide_ns", Some(false))?)
            .step_px(length("step_px")?)?
            .tick_height_px(length("tick_height_px")?)
    }
}

pub(super) fn read_layout(fields: &dyn TableLike) -> Result<Option<SignificanceLayout>> {
    fields
        .get("significance_layout")
        .map(|value| {
            SignificanceLayout::decode(value, None)
                .map_err(|error| error.with_prefix("significance_layout"))
        })
        .transpose()
}

impl Encode for SignificanceMark {
    fn encode(&self) -> Value {
        match self {
            Self::PValue(value) => value.encode(),
            Self::NotSignificant => "ns".into(),
            Self::OneStar => "*".into(),
            Self::TwoStars => "**".into(),
            Self::ThreeStars => "***".into(),
            Self::FourStars => "****".into(),
        }
    }
}

impl Codec for SignificanceMark {
    fn schema(ctx: &mut Schema) -> serde_json::Value {
        grammar::any_of([
            ctx.reference::<f64>(),
            grammar::choices(&["ns", "*", "**", "***", "****"]),
        ])
    }

    fn decode(item: &Item, _: Option<Self>) -> Result<Self> {
        let value = match item.as_str() {
            Some("ns") => Self::NotSignificant,
            Some("*") => Self::OneStar,
            Some("**") => Self::TwoStars,
            Some("***") => Self::ThreeStars,
            Some("****") => Self::FourStars,
            Some(_) => return Err(invalid("unknown significance mark")),
            None => Self::PValue(f64::decode(item, None)?),
        };
        Ok(value)
    }
}

const TARGET_VALUE: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("category"),
    grammar::optional::<RawKey>("series"),
];

const TARGET_FIELDS: &[grammar::Field] = &[
    grammar::role("category", false),
    grammar::role("series", false),
    grammar::custom("fixed", false, target_schema),
    grammar::role("values", false),
];

const MARK_MAP: &[grammar::Field] = &[
    grammar::mandatory::<String>("key"),
    grammar::mandatory::<SignificanceMark>("mark"),
];

const MARK_FIELDS: &[grammar::Field] = &[
    grammar::role("p_values", false),
    grammar::role("categories", false),
    grammar::custom("mapping", false, |ctx| {
        grammar::array(grammar::record(ctx, MARK_MAP))
    }),
    grammar::optional::<SignificanceMark>("fixed"),
    grammar::role("values", false),
];

const FACET_FIELDS: &[grammar::Field] = &[
    grammar::optional::<FacetCell>("fixed"),
    grammar::role("values", false),
    grammar::role("wrap", false),
    grammar::role("row", false),
    grammar::role("column", false),
];

const FACET_OVERRIDE: &[grammar::Field] = &[
    grammar::mandatory::<usize>("index"),
    grammar::mandatory::<FacetCell>("facet"),
];

const MANUAL_ATTACHED: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("attached")),
    grammar::custom("target", true, target_schema),
    grammar::mandatory::<SignificanceMark>("mark"),
    grammar::optional::<FacetCell>("facet"),
];

const MANUAL_PAIRWISE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("pairwise")),
    grammar::custom("left", true, target_schema),
    grammar::custom("right", true, target_schema),
    grammar::mandatory::<SignificanceMark>("mark"),
    grammar::optional::<FacetCell>("facet"),
];

const BATCH_ATTACHED: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("attached_batch")),
    grammar::custom("target", true, target_input_schema),
    grammar::optional::<String>("binding"),
    grammar::custom("marks", true, marks_schema),
    grammar::custom("facets", false, facets_schema),
    grammar::optional::<Option<Vec<usize>>>("rows"),
    grammar::custom("facet_overrides", false, |ctx| {
        grammar::array(grammar::record(ctx, FACET_OVERRIDE))
    }),
];

const BATCH_PAIRWISE: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("pairwise_batch")),
    grammar::custom("left", true, target_input_schema),
    grammar::custom("right", true, target_input_schema),
    grammar::optional::<String>("binding"),
    grammar::custom("marks", true, marks_schema),
    grammar::custom("facets", false, facets_schema),
    grammar::optional::<Option<Vec<usize>>>("rows"),
    grammar::custom("facet_overrides", false, |ctx| {
        grammar::array(grammar::record(ctx, FACET_OVERRIDE))
    }),
];

const BATCH_REF: &[grammar::Field] = &[
    grammar::custom("kind", true, |_| grammar::literal("batch_ref")),
    grammar::mandatory::<usize>("batch"),
    grammar::optional::<Option<Vec<usize>>>("rows"),
    grammar::custom("facet_overrides", false, |ctx| {
        grammar::array(grammar::record(ctx, FACET_OVERRIDE))
    }),
];

fn target_schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::record(ctx, TARGET_VALUE)
}

fn source_variants(
    ctx: &mut Schema,
    fields: &[grammar::Field],
    variants: &[(&[&str], &[&str])],
) -> serde_json::Value {
    grammar::one_of(variants.iter().map(|(allowed, required)| {
        let selected = fields
            .iter()
            .copied()
            .filter(|field| allowed.contains(&field.name))
            .collect::<Vec<_>>();
        let shape = if allowed.contains(&"fixed") {
            grammar::record(ctx, &selected)
        } else {
            grammar::group(ctx, &selected)
        };
        grammar::with(shape, grammar::required(required))
    }))
}

fn target_input_schema(ctx: &mut Schema) -> serde_json::Value {
    source_variants(
        ctx,
        TARGET_FIELDS,
        &[
            (&["fixed"], &["fixed"]),
            (&["values"], &["values"]),
            (&["category", "series"], &["category"]),
        ],
    )
}
fn marks_schema(ctx: &mut Schema) -> serde_json::Value {
    source_variants(
        ctx,
        MARK_FIELDS,
        &[
            (&["fixed"], &["fixed"]),
            (&["values"], &["values"]),
            (&["p_values"], &["p_values"]),
            (&["categories", "mapping"], &["categories", "mapping"]),
        ],
    )
}
fn facets_schema(ctx: &mut Schema) -> serde_json::Value {
    source_variants(
        ctx,
        FACET_FIELDS,
        &[
            (&["fixed"], &["fixed"]),
            (&["values"], &["values"]),
            (&["wrap"], &["wrap"]),
            (&["row", "column"], &["row", "column"]),
        ],
    )
}
pub(super) fn schema(ctx: &mut Schema, kind: crate::spec::PlotKind) -> serde_json::Value {
    let name = match (
        kind.admits_attached_significance(),
        kind.admits_pairwise_significance(),
    ) {
        (true, true) => "Significance",
        (true, false) => "AttachedSignificance",
        (false, true) => "PairwiseSignificance",
        (false, false) => "SignificanceReferences",
    };
    ctx.named(name, |ctx| {
        let mut variants = Vec::new();
        if kind.admits_attached_significance() {
            variants.push(grammar::record(ctx, MANUAL_ATTACHED));
            variants.push(grammar::record(ctx, BATCH_ATTACHED));
        }
        if kind.admits_pairwise_significance() {
            variants.push(grammar::record(ctx, MANUAL_PAIRWISE));
            variants.push(grammar::record(ctx, BATCH_PAIRWISE));
        }
        variants.push(grammar::record(ctx, BATCH_REF));
        grammar::array(grammar::one_of(variants))
    })
}
fn target_value(target: &SignificanceTarget) -> Result<Value> {
    let mut fields = InlineTable::new();
    fields.insert("category", portable_key(target.get_category())?);
    if let Some(series) = target.get_series() {
        fields.insert("series", portable_key(series)?);
    }
    Ok(fields.into())
}
fn read_target_value(item: &Item) -> Result<SignificanceTarget> {
    let fields = grammar::record_fields(item, TARGET_VALUE)?;
    let category = field::<RawKey>(fields, "category", None)?;
    portable_key(&category)?;
    if let Some(series) = fields.get("series") {
        let series = RawKey::decode(series, None)?;
        portable_key(&series)?;
        Ok(SignificanceTarget::category_series(category, series))
    } else {
        Ok(SignificanceTarget::category(category))
    }
}

fn required<'a>(fields: &'a dyn TableLike, name: &str) -> Result<&'a Item> {
    fields
        .get(name)
        .ok_or_else(|| invalid(format!("missing significance field {name:?}")))
}

type Adopted<T> = (T, Option<DataSourceInfo>);

fn read_target(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<Adopted<SignificanceTargetInput>>> {
    let mut group = Group::new(
        item,
        &grammar::names(TARGET_FIELDS),
        path,
        domain,
        fallback,
        requirements,
    )?;
    if let Some(fixed) = group.fields.get("fixed") {
        table(item, &["fixed"])?;
        let target = read_target_value(fixed)?;
        return Ok(Box::new(move |_| {
            Ok((SignificanceTargetInput::Fixed(target), None))
        }));
    }
    if group.fields.contains_key("values") {
        table(item, &["binding", "values"])?;
        let values = group.required("values", BindingValueType::SignificanceTargets)?;
        return Ok(Box::new(move |r| {
            let (values, source) = values.significance_targets(r)?;
            Ok((SignificanceTargetInput::Values(values), Some(source)))
        }));
    }
    let category = group.required("category", BindingValueType::Key)?;
    let series = group.optional("series", BindingValueType::Key)?;
    Ok(Box::new(move |r| {
        let category = category.key_category(r)?.key_values();
        let target = if let Some(series) = series {
            SignificanceTargetInput::CategorySeries(category, series.key_category(r)?.key_values())
        } else {
            SignificanceTargetInput::Column(category)
        };
        Ok((target, None))
    }))
}

fn capture_target(
    target: &SignificanceTargetInput,
    source: Option<&DataSourceInfo>,
    capture: &mut Capture,
    path: &str,
    role: &str,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    match target {
        SignificanceTargetInput::Column(values) => {
            fields.insert(
                "category",
                capture.keys(
                    values,
                    &format!("{role}_category"),
                    &format!("{path}.category"),
                )?,
            );
        }
        SignificanceTargetInput::CategorySeries(category, series) => {
            fields.insert(
                "category",
                capture.keys(
                    category,
                    &format!("{role}_category"),
                    &format!("{path}.category"),
                )?,
            );
            fields.insert(
                "series",
                capture.keys(series, &format!("{role}_series"), &format!("{path}.series"))?,
            );
        }
        SignificanceTargetInput::Fixed(value) => {
            fields.insert("fixed", target_value(value)?);
        }
        SignificanceTargetInput::Values(values) => {
            fields.insert(
                "values",
                capture.significance_targets(
                    source.expect("actual direct target source"),
                    values,
                    role,
                    &format!("{path}.values"),
                )?,
            );
        }
    }
    Ok(fields.into())
}

fn read_marks(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<Adopted<SignificanceMarkInput>>> {
    let mut group = Group::new(
        item,
        &grammar::names(MARK_FIELDS),
        path,
        domain,
        fallback,
        requirements,
    )?;
    if let Some(fixed) = group.fields.get("fixed") {
        table(item, &["fixed"])?;
        let mark = SignificanceMark::decode(fixed, None)?;
        return Ok(Box::new(move |_| {
            Ok((SignificanceMarkInput::Fixed(mark), None))
        }));
    }
    if group.fields.contains_key("values") {
        table(item, &["binding", "values"])?;
        let values = group.required("values", BindingValueType::SignificanceMarks)?;
        return Ok(Box::new(move |r| {
            let (values, source) = values.significance_marks(r)?;
            Ok((SignificanceMarkInput::Values(values), Some(source)))
        }));
    }
    if group.fields.contains_key("p_values") {
        table(item, &["binding", "p_values"])?;
        let values = group.required("p_values", BindingValueType::Numeric)?;
        return Ok(Box::new(move |r| {
            Ok((SignificanceMarkInput::PValues(values.numeric(r)?), None))
        }));
    }
    let values = group.required("categories", BindingValueType::Category)?;
    let mapping = array_items(required(group.fields, "mapping")?)?
        .map(|item| {
            let fields = grammar::record_fields(item, MARK_MAP)?;
            Ok((
                field::<String>(fields, "key", None)?,
                field::<SignificanceMark>(fields, "mark", None)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Box::new(move |r| {
        Ok((
            SignificanceMarkInput::Categories {
                values: values.category(r)?,
                mapping: mapping.into(),
            },
            None,
        ))
    }))
}

fn capture_marks(
    marks: &SignificanceMarkInput,
    source: Option<&DataSourceInfo>,
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut fields = InlineTable::new();
    match marks {
        SignificanceMarkInput::PValues(values) => {
            fields.insert(
                "p_values",
                capture.numeric(values, "p_values", &format!("{path}.p_values"))?,
            );
        }
        SignificanceMarkInput::Categories { values, mapping } => {
            fields.insert(
                "categories",
                capture.category(values, "mark_categories", &format!("{path}.categories"))?,
            );
            let mapping: toml_edit::Array = mapping
                .iter()
                .map(|(key, mark)| {
                    let mut fields = InlineTable::new();
                    fields.insert("key", key.encode());
                    fields.insert("mark", mark.encode());
                    Value::from(fields)
                })
                .collect();
            fields.insert("mapping", mapping.into());
        }
        SignificanceMarkInput::Fixed(mark) => {
            fields.insert("fixed", mark.encode());
        }
        SignificanceMarkInput::Values(values) => {
            fields.insert(
                "values",
                capture.significance_marks(
                    source.expect("actual original mark source"),
                    values,
                    &format!("{path}.values"),
                )?,
            );
        }
    }
    Ok(fields.into())
}

fn read_facets(
    item: &Item,
    path: &str,
    domain: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<Adopted<SignificanceFacetInput>>> {
    let mut group = Group::new(
        item,
        &grammar::names(FACET_FIELDS),
        path,
        domain,
        fallback,
        requirements,
    )?;
    if let Some(fixed) = group.fields.get("fixed") {
        table(item, &["fixed"])?;
        let cell = FacetCell::decode(fixed, None)?;
        return Ok(Box::new(move |_| {
            Ok((SignificanceFacetInput::Fixed(cell), None))
        }));
    }
    if group.fields.contains_key("values") {
        table(item, &["binding", "values"])?;
        let values = group.required("values", BindingValueType::FacetCells)?;
        return Ok(Box::new(move |r| {
            let (values, source) = values.facet_cells(r)?;
            Ok((SignificanceFacetInput::Values(values), Some(source)))
        }));
    }
    if group.fields.contains_key("wrap") {
        table(item, &["binding", "wrap"])?;
        let values = group.required("wrap", BindingValueType::Key)?;
        return Ok(Box::new(move |r| {
            Ok((
                SignificanceFacetInput::Split(FacetBinding::Wrap(
                    values.key_category(r)?.key_values(),
                )),
                None,
            ))
        }));
    }
    let row = group.required("row", BindingValueType::Key)?;
    let column = group.required("column", BindingValueType::Key)?;
    Ok(Box::new(move |r| {
        Ok((
            SignificanceFacetInput::Split(FacetBinding::Grid {
                row: row.key_category(r)?.key_values(),
                column: column.key_category(r)?.key_values(),
            }),
            None,
        ))
    }))
}

fn capture_facets(
    facets: &SignificanceFacetInput,
    source: Option<&DataSourceInfo>,
    capture: &mut Capture,
    path: &str,
) -> Result<Option<Value>> {
    let mut fields = InlineTable::new();
    match facets {
        SignificanceFacetInput::Unfaceted => return Ok(None),
        SignificanceFacetInput::Fixed(facet) => {
            fields.insert("fixed", facet.portable_value()?);
        }
        SignificanceFacetInput::Values(values) => {
            fields.insert(
                "values",
                capture.facet_cells(
                    source.expect("actual facet value source"),
                    values,
                    &format!("{path}.values"),
                )?,
            );
        }
        SignificanceFacetInput::Split(FacetBinding::Wrap(values)) => {
            fields.insert(
                "wrap",
                capture.keys(values, "result_facet", &format!("{path}.wrap"))?,
            );
        }
        SignificanceFacetInput::Split(FacetBinding::Grid { row, column }) => {
            fields.insert(
                "row",
                capture.keys(row, "result_row", &format!("{path}.row"))?,
            );
            fields.insert(
                "column",
                capture.keys(column, "result_column", &format!("{path}.column"))?,
            );
        }
    }
    Ok(Some(fields.into()))
}

fn facet_override(annotation: &SignificanceAnnotation) -> Option<&FacetCell> {
    let origin = match annotation {
        SignificanceAnnotation::Attached { origin, .. }
        | SignificanceAnnotation::Pairwise { origin, .. } => origin.as_ref()?,
    };
    origin
        .facet_overridden
        .then(|| annotation.facet_cell())
        .flatten()
}

fn manual_value(annotation: &SignificanceAnnotation) -> Result<Value> {
    let mut fields = InlineTable::new();
    if let Some(target) = annotation.at_target() {
        fields.insert("kind", "attached".into());
        fields.insert("target", target_value(target)?);
    } else {
        let (left, right) = annotation.endpoints().expect("actual pairwise mark");
        fields.insert("kind", "pairwise".into());
        fields.insert("left", target_value(left)?);
        fields.insert("right", target_value(right)?);
    }
    fields.insert("mark", annotation.mark().encode());
    if let Some(facet) = annotation.facet_cell() {
        fields.insert("facet", facet.portable_value()?);
    }
    Ok(fields.into())
}

fn read_manual(item: &Item, kind: &str) -> Result<SignificanceAnnotation> {
    let fields = if kind == "attached" {
        grammar::record_fields(item, MANUAL_ATTACHED)?
    } else {
        grammar::record_fields(item, MANUAL_PAIRWISE)?
    };
    let mark = field(fields, "mark", None)?;
    let facet = fields
        .get("facet")
        .map(|item| FacetCell::decode(item, None))
        .transpose()?;
    let value = if kind == "attached" {
        let mut annotation =
            Significance::at(read_target_value(required(fields, "target")?)?, mark);
        if let Some(facet) = facet {
            annotation = annotation.facet(facet);
        }
        annotation.into_annotation()
    } else {
        let mut annotation = Significance::between(
            read_target_value(required(fields, "left")?)?,
            read_target_value(required(fields, "right")?)?,
            mark,
        );
        if let Some(facet) = facet {
            annotation = annotation.facet(facet);
        }
        annotation.into_annotation()
    };
    value.validate()?;
    Ok(value)
}

fn restore_sources(
    mut annotations: Vec<SignificanceAnnotation>,
    sources: [Option<DataSourceInfo>; 4],
) -> Vec<SignificanceAnnotation> {
    if let Some(original) = annotations
        .first()
        .and_then(SignificanceAnnotation::binding)
    {
        let mut binding = original.clone();
        for (slot, source) in binding.direct_sources.iter_mut().zip(sources) {
            if source.is_some() {
                *slot = source;
            }
        }
        let binding = Arc::new(binding);
        for value in &mut annotations {
            match value {
                SignificanceAnnotation::Attached { origin, .. }
                | SignificanceAnnotation::Pairwise { origin, .. } => {
                    origin.as_mut().expect("actual batch origin").binding = binding.clone();
                }
            }
        }
    }
    annotations
}

struct BatchSelection {
    rows: Option<Vec<usize>>,
    overrides: Vec<(usize, FacetCell)>,
}

impl BatchSelection {
    fn read(fields: &dyn TableLike) -> Result<Self> {
        let rows: Option<Vec<usize>> = field(fields, "rows", Some(None))?;
        let overrides = read_overrides(fields, rows.as_deref())?;
        Ok(Self { rows, overrides })
    }

    fn select(self, annotations: &[SignificanceAnnotation]) -> Result<Vec<SignificanceAnnotation>> {
        let Self { rows, overrides } = self;
        let mut selected = if let Some(rows) = rows {
            rows.into_iter()
                .map(|row| {
                    annotations.get(row).cloned().ok_or_else(|| {
                        invalid(format!(
                            "significance result row {row} is outside the supplied batch"
                        ))
                    })
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            annotations.to_vec()
        };
        for (index, cell) in overrides {
            let annotation = selected
                .get_mut(index)
                .ok_or_else(|| invalid("significance facet override has no selected occurrence"))?;
            match annotation {
                SignificanceAnnotation::Attached { facet, origin, .. }
                | SignificanceAnnotation::Pairwise { facet, origin, .. } => {
                    *facet = Some(cell);
                    origin
                        .as_mut()
                        .expect("actual batch origin")
                        .facet_overridden = true;
                }
            }
        }
        Ok(selected)
    }
}

fn read_overrides(
    fields: &dyn TableLike,
    rows: Option<&[usize]>,
) -> Result<Vec<(usize, FacetCell)>> {
    let mut overrides = Vec::new();
    if let Some(items) = fields.get("facet_overrides") {
        let mut seen = std::collections::HashSet::new();
        for item in array_items(items)? {
            let fields = grammar::record_fields(item, FACET_OVERRIDE)?;
            let index = field(fields, "index", None)?;
            if !seen.insert(index) {
                return Err(invalid("duplicate significance facet override"));
            }
            if rows.is_some_and(|rows| index >= rows.len()) {
                return Err(invalid("significance override index outside selected rows"));
            }
            overrides.push((index, field(fields, "facet", None)?));
        }
    }
    Ok(overrides)
}

fn read_batch(
    item: &Item,
    kind: &str,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<Vec<SignificanceAnnotation>>> {
    let attached = kind == "attached_batch";
    let fields = if attached {
        grammar::record_fields(item, BATCH_ATTACHED)?
    } else {
        grammar::record_fields(item, BATCH_PAIRWISE)?
    };
    let binding = fields
        .get("binding")
        .map(|item| String::decode(item, None))
        .transpose()?;
    let fallback = binding.as_deref().or(fallback);
    let domain = format!("{path}.rows");
    let left_name = if attached { "target" } else { "left" };
    let left = read_target(
        required(fields, left_name)?,
        &format!("{path}.{left_name}"),
        &domain,
        fallback,
        requirements,
    )?;
    let right = if attached {
        None
    } else {
        Some(read_target(
            required(fields, "right")?,
            &format!("{path}.right"),
            &domain,
            fallback,
            requirements,
        )?)
    };
    let marks = read_marks(
        required(fields, "marks")?,
        &format!("{path}.marks"),
        &domain,
        fallback,
        requirements,
    )?;
    let facets = fields
        .get("facets")
        .map(|item| {
            read_facets(
                item,
                &format!("{path}.facets"),
                &domain,
                fallback,
                requirements,
            )
        })
        .transpose()?;
    Ok(Box::new(move |resolver| {
        let (facets, facet_source) = if let Some(build) = facets {
            build(resolver)?
        } else {
            (SignificanceFacetInput::Unfaceted, None)
        };
        let (left, left_source) = left(resolver)?;
        let (marks, mark_source) = marks(resolver)?;
        let (annotations, right_source) = if let Some(right) = right {
            let (right, source) = right(resolver)?;
            (
                significance_pairwise(left, right, marks, facets)?
                    .into_iter()
                    .map(Significance::into_annotation)
                    .collect(),
                source,
            )
        } else {
            (
                significance_attached(left, marks, facets)?
                    .into_iter()
                    .map(Significance::into_annotation)
                    .collect(),
                None,
            )
        };
        Ok(restore_sources(
            annotations,
            [left_source, right_source, mark_source, facet_source],
        ))
    }))
}

fn batch_value(
    binding: &SignificanceBinding,
    capture: &mut Capture,
    path: &str,
) -> Result<InlineTable> {
    capture.table_group("results", |capture| {
        let mut fields = InlineTable::new();
        let sources = &binding.direct_sources;
        if let Some(target) = binding.get_attached() {
            fields.insert("kind", "attached_batch".into());
            fields.insert(
                "target",
                capture_target(
                    target,
                    sources[0].as_ref(),
                    capture,
                    &format!("{path}.target"),
                    "target",
                )?,
            );
        } else {
            let (left, right) = binding.get_pairwise().expect("actual pairwise batch");
            fields.insert("kind", "pairwise_batch".into());
            fields.insert(
                "left",
                capture_target(
                    left,
                    sources[0].as_ref(),
                    capture,
                    &format!("{path}.left"),
                    "left",
                )?,
            );
            fields.insert(
                "right",
                capture_target(
                    right,
                    sources[1].as_ref(),
                    capture,
                    &format!("{path}.right"),
                    "right",
                )?,
            );
        }
        fields.insert(
            "marks",
            capture_marks(
                binding.marks(),
                sources[2].as_ref(),
                capture,
                &format!("{path}.marks"),
            )?,
        );
        if let Some(value) = capture_facets(
            binding.facets(),
            sources[3].as_ref(),
            capture,
            &format!("{path}.facets"),
        )? {
            fields.insert("facets", value);
        }
        Ok(fields)
    })
}

fn capture_selection(
    fields: &mut InlineTable,
    binding: &SignificanceBinding,
    annotations: &[SignificanceAnnotation],
) -> Result<()> {
    let rows = annotations
        .iter()
        .map(|annotation| annotation.binding_row().expect("actual batch row"))
        .collect::<Vec<_>>();
    if !rows.iter().copied().eq(0..binding.row_count()) {
        fields.insert("rows", rows.encode());
    }
    let overrides = annotations
        .iter()
        .enumerate()
        .filter_map(|(index, annotation)| facet_override(annotation).map(|facet| (index, facet)))
        .map(|(index, facet)| {
            let mut fields = InlineTable::new();
            fields.insert("index", index.encode());
            fields.insert("facet", facet.portable_value()?);
            Ok(Value::from(fields))
        })
        .collect::<Result<toml_edit::Array>>()?;
    if !overrides.is_empty() {
        fields.insert("facet_overrides", overrides.into());
    }

    Ok(())
}

pub(super) fn capture(
    annotations: &[SignificanceAnnotation],
    capture: &mut Capture,
    path: &str,
) -> Result<Value> {
    let mut records = toml_edit::Array::new();
    let mut remaining = annotations;
    let mut batches: Vec<(&SignificanceBinding, usize)> = Vec::new();
    while let Some(first) = remaining.first() {
        crate::operation::check()?;
        if let Some(binding) = first.binding() {
            let count = remaining
                .iter()
                .take_while(|annotation| {
                    annotation
                        .binding()
                        .is_some_and(|other| std::ptr::eq(binding, other))
                })
                .count();
            let (batch, rest) = remaining.split_at(count);
            let mut fields = if let Some((_, index)) = batches
                .iter()
                .find(|(previous, _)| std::ptr::eq(*previous, binding))
            {
                let mut fields = InlineTable::new();
                fields.insert("kind", "batch_ref".into());
                fields.insert("batch", index.encode());
                fields
            } else {
                let index = records.len();
                let fields = batch_value(binding, capture, &format!("{path}[{index}]"))?;
                batches.push((binding, index));
                fields
            };
            capture_selection(&mut fields, binding, batch)?;
            records.push(fields);
            remaining = rest;
        } else {
            records.push(manual_value(first)?);
            remaining = &remaining[1..];
        }
    }
    Ok(records.into())
}

enum Record {
    Manual(Box<SignificanceAnnotation>),
    Batch {
        index: usize,
        build: Supply<Vec<SignificanceAnnotation>>,
        selection: BatchSelection,
    },
    BatchRef {
        index: usize,
        selection: BatchSelection,
    },
}

pub(super) fn read(
    family: crate::spec::PlotKind,
    item: &Item,
    path: &str,
    fallback: Option<&str>,
    requirements: &mut Vec<BindingRequirement>,
) -> Result<Supply<Vec<SignificanceAnnotation>>> {
    let mut records = Vec::new();
    let mut referenced = std::collections::HashSet::new();
    for (index, item) in array_items(item)?.enumerate() {
        let fields = item
            .as_table_like()
            .ok_or_else(|| invalid("significance declaration must be a table"))?;
        let kind = field::<String>(fields, "kind", None)?;
        match kind.as_str() {
            "attached" | "attached_batch" if !family.admits_attached_significance() => {
                return Err(invalid(format!(
                    "{path}[{index}]: attached significance is unsupported for {}",
                    family.name()
                )));
            }
            "pairwise" | "pairwise_batch" if !family.admits_pairwise_significance() => {
                return Err(invalid(format!(
                    "{path}[{index}]: pairwise significance is unsupported for {}",
                    family.name()
                )));
            }
            "attached" | "pairwise" => {
                records.push(Record::Manual(Box::new(read_manual(item, &kind)?)));
            }
            "attached_batch" | "pairwise_batch" => {
                records.push(Record::Batch {
                    index,
                    build: read_batch(
                        item,
                        &kind,
                        &format!("{path}[{index}]"),
                        fallback,
                        requirements,
                    )?,
                    selection: BatchSelection::read(fields)?,
                });
            }
            "batch_ref" => {
                grammar::record_fields(item, BATCH_REF)?;
                let index = field(fields, "batch", None)?;
                if !matches!(records.get(index), Some(Record::Batch { .. })) {
                    return Err(invalid(
                        "significance batch reference must identify an earlier batch declaration",
                    ));
                }
                referenced.insert(index);
                records.push(Record::BatchRef {
                    index,
                    selection: BatchSelection::read(fields)?,
                });
            }
            _ => return Err(invalid("unknown significance declaration")),
        }
    }
    Ok(Box::new(move |resolver| {
        let mut annotations = Vec::new();
        let mut batches = std::collections::HashMap::new();
        for record in records {
            match record {
                Record::Manual(value) => annotations.push(*value),
                Record::Batch {
                    index,
                    build,
                    selection,
                } => {
                    let batch = build(resolver)?;
                    annotations.extend(selection.select(&batch)?);
                    if referenced.contains(&index) {
                        batches.insert(index, batch);
                    }
                }
                Record::BatchRef { index, selection } => {
                    annotations.extend(selection.select(&batches[&index])?);
                }
            }
        }
        Ok(annotations)
    }))
}
