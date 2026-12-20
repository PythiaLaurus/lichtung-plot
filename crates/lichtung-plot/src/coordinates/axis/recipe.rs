//! Portable ruler declarations shared by grid slots and ordinary composition content.
use toml_edit::{Array, InlineTable, Item, TableLike, Value};

use super::{
    parts::Parts, Axis, AxisInput, AxisOptions, AxisOrigin, AxisRef, AxisSide, AxisSource,
    PanelPath, Ticks,
};
use crate::{
    builder::recipe::{encode_labels, non_grid_labels_schema, overrides, read_labels},
    coordinates::CategoryLabelSelection,
    data::{AxisValues, DurationUnit, KeyValues, RawKey},
    formatting::Labels,
    recipe::{
        boxes::{self, Formulas, ReadScope},
        capture::{portable_key, Capture},
        codec::{array_items, choice, field, invalid, table, Codec, Encode, TryEncode, Writer},
        declaration::{BindingRequirement, BindingValueType, Group, Inputs},
        plot_input,
        resolve::{DataReference, Resolver},
        schema::{self as grammar, Schema},
    },
    Result, Text,
};

mod style;
pub(crate) use style::{axis_style_schema, ticks_style_schema, Style};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Band {
    Major,
    Minor,
}
choice!(Band {Major=>"major", Minor=>"minor"});

#[derive(Clone, Copy)]
struct BandOptions {
    band: Band,
    labels: bool,
}

impl BandOptions {
    fn unpack<'a>(key: &str, item: &'a Item) -> Result<(Option<Self>, &'a Item)> {
        if key == "axis" {
            return Ok((None, item));
        }
        let fields = table(item, &["axis", "band", "show_labels"])?;
        let band = field(fields, "band", None)?;
        let labels = field(fields, "show_labels", Some(band == Band::Major))?;
        Ok((
            Some(Self { band, labels }),
            fields
                .get("axis")
                .ok_or_else(|| invalid("ticks requires axis"))?,
        ))
    }

    fn ticks(self, axis: &Axis) -> Ticks {
        match self.band {
            Band::Major => Ticks::major(axis),
            Band::Minor => Ticks::minor(axis),
        }
        .show_labels(self.labels)
    }

    fn wrap(self, axis: Value) -> Value {
        let mut fields = InlineTable::new();
        fields.insert("band", self.band.encode());
        fields.insert("show_labels", self.labels.encode());
        fields.insert("axis", axis);
        fields.into()
    }
}

fn band_schema(ctx: &mut Schema, axis: serde_json::Value) -> serde_json::Value {
    grammar::object(
        [
            ("band", ctx.reference::<Band>()),
            ("show_labels", ctx.reference::<bool>()),
            ("axis", axis),
        ],
        &["band", "axis"],
    )
}

pub(crate) fn ticks_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("TickBand", |ctx| {
        let axis = axis_schema(ctx);
        band_schema(ctx, axis)
    })
}

const PARTS: &[grammar::Field] = &[
    grammar::optional::<bool>("show_labels"),
    grammar::optional::<bool>("show_ticks"),
    grammar::optional::<bool>("show_spine"),
    grammar::optional::<bool>("show_title"),
];

impl Parts {
    fn capture(self, fields: &mut InlineTable) {
        fields.insert("show_labels", self.labels.encode());
        fields.insert("show_ticks", self.ticks.encode());
        fields.insert("show_spine", self.spine.encode());
        fields.insert("show_title", self.title.encode());
    }

    fn read(fields: &dyn TableLike) -> Result<Self> {
        Ok(Self {
            labels: field(fields, "show_labels", Some(true))?,
            ticks: field(fields, "show_ticks", Some(true))?,
            spine: field(fields, "show_spine", Some(true))?,
            title: field(fields, "show_title", Some(true))?,
        })
    }
}

const BORROW: &[grammar::Field] = &[
    grammar::mandatory::<PanelPath>("panel"),
    grammar::mandatory::<AxisRef>("axis"),
];
const OVERRIDE: &[grammar::Field] = &[
    grammar::mandatory::<RawKey>("key"),
    grammar::custom("label", true, Text::recipe_content_schema),
];
const CATEGORIES: &[grammar::Field] = &[
    grammar::optional::<Vec<RawKey>>("order"),
    grammar::optional::<CategoryLabelSelection>("selection"),
    grammar::custom("labels", false, non_grid_labels_schema),
    grammar::custom("overrides", false, |ctx| {
        grammar::array(grammar::record(ctx, OVERRIDE))
    }),
];

const FIELDS: &[grammar::Field] = &[
    grammar::custom("side", false, |_| {
        grammar::choices(&["bottom", "left", "top", "right"])
    }),
    grammar::custom("source", false, |ctx| grammar::record(ctx, BORROW)),
    grammar::custom("values", false, DataReference::vector_schema),
    grammar::custom("values_type", false, |_| {
        grammar::choices(&["numeric", "category", "keys", "date", "instant", "duration"])
    }),
    grammar::optional::<crate::data::CfTimeReference>("values_cf_time"),
    grammar::custom("values_duration_unit", false, |_| {
        grammar::choices(plot_input::DURATION_UNITS)
    }),
    grammar::custom("categories", false, |ctx| grammar::record(ctx, CATEGORIES)),
    grammar::custom("options", false, overrides::axis_options_portable_schema),
];

pub(crate) fn axis_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("IndependentAxis", |ctx| {
        let shape = grammar::group(ctx, &[FIELDS, PARTS].concat());
        let shape = grammar::with(shape, grammar::exclusive(&["side", "source"]));
        grammar::with(shape, serde_json::json!({
            "dependentRequired":{
                "values":["side"], "values_type":["values"], "binding":["values"],
                "values_cf_time":["values_type"], "values_duration_unit":["values_type"], "categories":["values_type"]
            },
            "dependentSchemas":{
                "values_cf_time":{"properties":{"values_type":{"const":"instant"}}},
                "values_duration_unit":{"properties":{"values_type":{"const":"duration"}}},
                "categories":{"properties":{"values_type":{"enum":["keys","category"]}}},
                "source":{"properties":{"options":{"propertyNames":{"enum":["visible","label"]}}}}
            },
            "if":{"not":{"anyOf":[{"required":["values"]},{"required":["source"]}]}},
            "then":{"required":["options"],"properties":{"options":{"required":["window"],"properties":{"window":{"type":"array"}}}}}
        }))
    })
}

impl AxisSource {
    pub(crate) fn into_rail(self) -> Result<crate::layout::PlotComponent> {
        let band = self.band();
        self.declaration.rail(band)
    }

    fn band(&self) -> Option<BandOptions> {
        self.ticks_only.then_some(BandOptions {
            band: if self.minor_only {
                Band::Minor
            } else {
                Band::Major
            },
            labels: self.parts.labels,
        })
    }

    fn wrap(&self, axis: Value) -> (&'static str, Value) {
        match self.band() {
            None => ("axis", axis),
            Some(band) => ("ticks", band.wrap(axis)),
        }
    }

    pub(crate) fn capture_recipe(
        &self,
        fields: &mut InlineTable,
        context: &mut Capture,
        path: &str,
    ) -> Result<()> {
        let path = format!("{path}.{}axis", if self.ticks_only { "ticks." } else { "" });
        let axis = self
            .declaration
            .capture_recipe_axis(context, &path)
            .map_err(|error| error.with_prefix(&path))?;
        let (key, value) = self.wrap(axis);
        fields.insert(key, value);
        Ok(())
    }
}

impl Axis {
    pub(crate) fn capture_recipe_axis(&self, context: &mut Capture, path: &str) -> Result<Value> {
        boxes::capture(context, |context, writer| {
            self.capture(context, path, writer)
        })
    }

    fn capture(&self, context: &mut Capture, path: &str, mut writer: Writer<'_>) -> Result<Value> {
        let mut fields = InlineTable::new();
        self.parts.capture(&mut fields);
        if let Some(title) = &self.options.label {
            title.validate_recipe_text("axis title")?;
        }
        for text in self.options.display_labels() {
            text.validate_recipe_text("axis tick label")?;
        }
        fields.insert(
            "options",
            overrides::encode_axis_options_portable(&self.options, writer.as_deref_mut())?,
        );
        if let Some((panel, axis)) = self.get_source() {
            let mut source = InlineTable::new();
            source.insert("panel", panel.encode());
            source.insert("axis", axis.encode());
            fields.insert("source", source.into());
        } else {
            fields.insert("side", self.side.as_str().into());
        }
        if let Some(values) = self.get_values() {
            let role = format!("{path}.values");
            if let AxisValues::Keys(keys) = values {
                fields.insert("values_type", "keys".into());
                fields.insert(
                    "values",
                    context.keys(&KeyValues::Raw(keys.clone()), "values", &role)?,
                );
            } else {
                plot_input::capture_axis_at(
                    values,
                    "values",
                    "values_type",
                    &role,
                    &mut fields,
                    context,
                )?;
            }
        }
        if let Some(categories) = self.categories() {
            let mut settings = InlineTable::new();
            if categories.ordered {
                let order = categories
                    .keys
                    .iter()
                    .map(portable_key)
                    .collect::<Result<Array>>()?;
                settings.insert("order", order.into());
            }
            settings.insert("selection", categories.selection.encode());
            settings.insert("labels", encode_labels(&categories.labels, context, path)?);
            let mut overrides = Array::new();
            for key in &categories.keys {
                if let Some(label) = self.get_category_label(key) {
                    label.validate_recipe_text("axis category label")?;
                    let mut row = InlineTable::new();
                    row.insert("key", portable_key(key)?);
                    row.insert("label", label.try_encode(writer.as_deref_mut())?);
                    overrides.push(Value::from(row));
                }
            }
            if !overrides.is_empty() {
                settings.insert("overrides", overrides.into());
            }
            fields.insert("categories", settings.into());
        }
        Ok(fields.into())
    }

    fn rail(self, band: Option<BandOptions>) -> Result<crate::layout::PlotComponent> {
        match band {
            None => self.try_into(),
            Some(options) => options.ticks(&self).try_into(),
        }
    }

    fn admit_band(self, band: Option<BandOptions>) -> Result<AxisSource> {
        match band {
            None => self.admit(),
            Some(options) => options.ticks(&self).admit(),
        }
    }
}

struct CategorySettings {
    order: Option<Vec<RawKey>>,
    labels: Labels,
    selection: CategoryLabelSelection,
    overrides: Vec<(RawKey, Text)>,
}

impl CategorySettings {
    fn read(item: &Item, path: &str, inputs: &mut Inputs) -> Result<Self> {
        let fields = grammar::record_fields(item, CATEGORIES)?;
        let labels = fields
            .get("labels")
            .map(|item| read_labels(item, path, None, false, &mut inputs.bindings))
            .transpose()?
            .map(|(labels, _)| labels)
            .unwrap_or_default();
        let mut overrides = Vec::new();
        if let Some(entries) = fields.get("overrides") {
            let mut seen = std::collections::HashSet::new();
            for item in array_items(entries)? {
                let row = grammar::record_fields(item, OVERRIDE)?;
                let key = field::<RawKey>(row, "key", None)?;
                if !seen.insert(key.clone()) {
                    return Err(invalid("repeated category label key"));
                }
                overrides.push((
                    key,
                    field::<Text>(row, "label", None)?.require_recipe_content("category label")?,
                ));
            }
        }
        Ok(Self {
            order: fields
                .get("order")
                .map(|_| field(fields, "order", None))
                .transpose()?,
            labels,
            selection: field(fields, "selection", Some(CategoryLabelSelection::all()))?,
            overrides,
        })
    }

    fn apply(self, mut axis: Axis) -> Result<Axis> {
        if let Some(order) = self.order {
            axis = axis.category_order(order)?;
        }
        axis = axis.labels(self.labels)?.category_labels(self.selection)?;
        for (key, label) in self.overrides {
            axis = axis.category_label(key, label)?;
        }
        Ok(axis)
    }
}

enum Origin {
    Window(AxisSide),
    Data(AxisSide, Box<BindingRequirement>, String, DurationUnit),
    Panel(PanelPath, AxisRef),
}

pub(crate) struct Blueprint {
    origin: Origin,
    options: AxisOptions,
    parts: Parts,
    band: Option<BandOptions>,
    categories: Option<CategorySettings>,
    formulas: Formulas,
    path: String,
}

impl Blueprint {
    pub(crate) fn read(
        key: &str,
        item: &Item,
        path: &str,
        fallback: Option<&str>,
        inputs: &mut Inputs,
    ) -> Result<Self> {
        let (band, item) = BandOptions::unpack(key, item)?;
        let path = if band.is_some() {
            format!("{path}.axis")
        } else {
            path.to_owned()
        };
        let scope = ReadScope::begin();
        let mut group = Group::new(
            item,
            &grammar::names(&[FIELDS, PARTS].concat()),
            &path,
            format!("{path}.rows"),
            fallback,
            &mut inputs.bindings,
        )?;
        let fields = group.fields;
        let options = fields
            .get("options")
            .map(overrides::decode_axis_options_portable)
            .transpose()?
            .unwrap_or_default();
        let parts = Parts::read(fields)?;
        let kind = field::<String>(fields, "values_type", Some("numeric".into()))?;
        if !fields.contains_key("values")
            && [
                "binding",
                "values_type",
                "values_duration_unit",
                "values_cf_time",
            ]
            .iter()
            .any(|key| fields.contains_key(key))
        {
            return Err(invalid(
                "axis binding, type and temporal metadata require values",
            ));
        }
        let origin = if let Some(source) = fields.get("source") {
            if fields.contains_key("side")
                || fields.contains_key("values")
                || options.has_borrowed_conflict()
            {
                return Err(invalid("borrowed axis cannot override its supplier's side, values or scientific options"));
            }
            let source = grammar::record_fields(source, BORROW)?;
            Origin::Panel(field(source, "panel", None)?, field(source, "axis", None)?)
        } else {
            let side = AxisSide::parse(&field::<String>(fields, "side", None)?)?;
            if fields.contains_key("values") {
                let ty = if kind == "keys" {
                    BindingValueType::Key
                } else {
                    plot_input::axis_binding_type(&kind, true)?
                };
                let unit = plot_input::read_duration_unit(fields, "values_duration_unit", &kind)?;
                Origin::Data(
                    side,
                    Box::new(group.required("values", ty)?),
                    kind.clone(),
                    unit,
                )
            } else {
                if options.get_axis_limits().is_none() {
                    return Err(invalid(
                        "axis requires values, a source or an explicit window",
                    ));
                }
                Origin::Window(side)
            }
        };
        let categories = if let Some(settings) = fields.get("categories") {
            if !matches!(kind.as_str(), "keys" | "category") {
                return Err(invalid("category settings require categorical values"));
            }
            Some(CategorySettings::read(settings, &path, inputs)?)
        } else {
            None
        };
        let formulas = scope.finish(item, &path, &mut inputs.bindings)?;
        Ok(Self {
            origin,
            options,
            parts,
            band,
            categories,
            formulas,
            path,
        })
    }

    pub(crate) fn build(mut self, resolver: &mut Resolver<'_>) -> Result<AxisSource> {
        let band = self.band;
        let path = std::mem::take(&mut self.path);
        self.build_axis(resolver)?
            .admit_band(band)
            .map_err(|e| e.with_prefix(&path))
    }

    pub(crate) fn build_rail(
        self,
        resolver: &mut Resolver<'_>,
    ) -> Result<crate::layout::PlotComponent> {
        let band = self.band;
        self.build_axis(resolver)?.rail(band)
    }

    pub(crate) fn build_axis(self, resolver: &mut Resolver<'_>) -> Result<Axis> {
        self.formulas.resolve(resolver)?;
        let mut axis = match self.origin {
            Origin::Panel(path, axis) => Axis::from_panel(path, axis),
            Origin::Window(side) => Axis {
                side,
                parts: self.parts,
                options: crate::data::source::source_arc(AxisOptions::new())?,
                origin: AxisOrigin::Window,
                identity: crate::data::InstanceId::new(),
            },
            Origin::Data(side, role, kind, unit) => {
                let values = if kind == "keys" {
                    match role.key_category(resolver)?.key_values() {
                        KeyValues::Raw(keys) => AxisValues::Keys(keys),
                        KeyValues::Strings(values) => AxisValues::Category(values),
                    }
                } else {
                    plot_input::resolve_axis(&role, &kind, unit, resolver)?
                };
                values.into_axis(side)?
            }
        };
        if let Some(categories) = self.categories {
            axis = categories.apply(axis)?;
        }
        axis.parts = self.parts;
        Ok(axis.options(self.options))
    }
}
