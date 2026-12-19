//! Only display requests cross a style boundary. The receiving declaration
//! supplies its physical side, source, category keys, tick positions and text.
use std::sync::Arc;
use toml_edit::{InlineTable, Item, TableLike, Value};

use super::{band_schema, AxisOptions, AxisSource, BandOptions, Parts, PARTS};
use crate::{
    builder::recipe::{overrides, style::time},
    coordinates::{CategoryLabelSelection, MajorTicks, TimeTicks},
    numeric::format::NumericFormatStyle,
    recipe::{
        codec::{field, invalid, Encode, TryEncode},
        schema::{self as grammar, Schema},
        style::ProseStyle,
    },
    NumericFormat, Result,
};

const FIELDS: &[grammar::Field] = &[
    grammar::optional::<bool>("visible"),
    grammar::optional::<ProseStyle>("label"),
    grammar::optional::<ProseStyle>("tick_label"),
    grammar::optional::<CategoryLabelSelection>("category_labels"),
    grammar::custom("format", false, NumericFormat::style_schema),
    grammar::custom("minor_format", false, NumericFormat::style_schema),
    grammar::custom("time", false, time::schema),
];

pub(crate) fn axis_style_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("IndependentAxisStyle", |ctx| {
        grammar::record(ctx, &[PARTS, FIELDS].concat())
    })
}
pub(crate) fn ticks_style_schema(ctx: &mut Schema) -> serde_json::Value {
    ctx.named("TickBandStyle", |ctx| {
        let axis = axis_style_schema(ctx);
        band_schema(ctx, axis)
    })
}

pub(crate) struct Style {
    parts: Parts,
    visible: bool,
    band: Option<BandOptions>,
    label: ProseStyle,
    tick_label: ProseStyle,
    category_labels: Option<CategoryLabelSelection>,
    format: Option<NumericFormatStyle>,
    minor_format: Option<NumericFormatStyle>,
    time: Option<TimeTicks>,
}

impl Style {
    pub(crate) fn read(key: &str, item: &Item) -> Result<Self> {
        let (band, item) = BandOptions::unpack(key, item)?;
        let fields = grammar::record_fields(item, &[PARTS, FIELDS].concat())?;
        Ok(Self {
            parts: Parts::read(fields)?,
            visible: field(fields, "visible", Some(true))?,
            band,
            label: ProseStyle::read(fields, "label")?,
            tick_label: ProseStyle::read(fields, "tick_label")?,
            category_labels: fields
                .get("category_labels")
                .map(|_| field(fields, "category_labels", None))
                .transpose()?,
            format: fields
                .get("format")
                .map(NumericFormat::from_style_value)
                .transpose()?,
            minor_format: fields
                .get("minor_format")
                .map(NumericFormat::from_style_value)
                .transpose()?,
            time: fields.get("time").map(time::read).transpose()?,
        })
    }

    pub(crate) fn capture(source: &AxisSource) -> Result<(&'static str, Value)> {
        let axis = &source.declaration;
        Ok(source.wrap(Self::encode(
            axis.parts,
            axis.get_options(),
            axis.categories().map(|c| &c.selection),
        )?))
    }

    pub(crate) fn project(source: &dyn TableLike) -> Result<Option<(&'static str, Value)>> {
        for key in ["axis", "ticks"] {
            let Some(item) = source.get(key) else {
                continue;
            };
            let (band, item) = BandOptions::unpack(key, item)?;
            let fields = item
                .as_table_like()
                .ok_or_else(|| invalid("expected an axis declaration"))?;
            let options = fields
                .get("options")
                .map(overrides::decode_axis_options_portable)
                .transpose()?
                .unwrap_or_default();
            let selection = item
                .get("categories")
                .and_then(|s| s.as_table_like())
                .map(|f| field(f, "selection", Some(CategoryLabelSelection::all())))
                .transpose()?;
            let axis = Self::encode(Parts::read(fields)?, &options, selection.as_ref())?;
            return Ok(Some((
                key,
                match band {
                    Some(band) => band.wrap(axis),
                    None => axis,
                },
            )));
        }
        Ok(None)
    }

    fn encode(
        parts: Parts,
        options: &AxisOptions,
        selection: Option<&CategoryLabelSelection>,
    ) -> Result<Value> {
        let mut fields = InlineTable::new();
        parts.capture(&mut fields);
        fields.insert("visible", options.visible.encode());
        if let Some(label) = &options.label {
            ProseStyle::insert(&mut fields, "label", label)?;
        }
        if let Some(selection) = selection {
            fields.insert("category_labels", selection.encode());
        }
        let mut common = None;
        for label in options.display_labels().filter(|t| !t.empty_tick()) {
            let style = ProseStyle::capture(label)?;
            if common.as_ref().is_some_and(|prev| prev != &style) {
                return Err(invalid(
                    "different exact tick appearances have no stable per-tick role",
                ));
            }
            common = Some(style);
        }
        if let Some(style) = common.filter(|s| !s.is_empty()) {
            fields.insert("tick_label", style.try_encode(None)?);
        }
        for (key, format) in [
            ("format", &options.format),
            ("minor_format", &options.minor_ticks.format),
        ] {
            if let Some(format) = format {
                fields.insert(key, format.style_recipe_value(false)?);
            }
        }
        if let Some(ticks) = &options.time_generation {
            if ticks.get_format().is_some() || ticks.get_zone().is_some() {
                let display = time::with_presentation(TimeTicks::automatic(), ticks)?;
                fields.insert("time", time::presentation(&display)?);
            }
        }
        Ok(fields.into())
    }

    pub(crate) fn apply(self, target: &mut AxisSource) -> Result<()> {
        let band = self.band;
        *target = self.styled_axis(target)?.admit_band(band)?;
        Ok(())
    }

    pub(crate) fn rail(self, target: &AxisSource) -> Result<crate::layout::PlotComponent> {
        let band = self.band;
        self.styled_axis(target)?.rail(band)
    }

    fn styled_axis(self, target: &AxisSource) -> Result<super::Axis> {
        if self.band.map(|b| b.band) != target.band().map(|b| b.band) {
            return Err(invalid("incompatible Axis or major/minor Ticks style role"));
        }
        let mut axis = target.declaration.clone();
        axis.parts = self.parts;
        if let Some(selection) = self.category_labels {
            if axis
                .categories()
                .is_none_or(|categories| categories.selection != selection)
            {
                axis = axis.category_labels(selection)?;
            }
        }
        let options = Arc::make_mut(&mut axis.options);
        options.visible = self.visible;
        options.patch.visible = true;
        if let Some(label) = &mut options.label {
            self.label.apply(label, "axis.label")?;
        } else if !self.label.is_empty() {
            return Err(invalid("missing axis title for style"));
        }
        if let Some(style) = self.time {
            if target.temporal().is_none() {
                return Err(invalid("time style requires a temporal axis"));
            }
            let ticks = options.time_generation.take().unwrap_or_default();
            options.time_generation = Some(time::with_presentation(ticks, &style)?);
            options.patch.time_generation_clear = false;
        }
        if let Some(style) = self.format {
            options.format =
                NumericFormat::apply_recipe_style(Some(style), options.format.as_deref())?
                    .map(Arc::new);
            options.patch.format_clear = false;
        }
        if let Some(style) = self.minor_format {
            options.minor_ticks.format = NumericFormat::apply_recipe_style(
                Some(style),
                options.minor_ticks.format.as_deref(),
            )?
            .map(Arc::new);
            options.patch.minor_format_clear = false;
        }
        if !self.tick_label.is_empty() || options.has_display_ticks() {
            let mut ticks = axis.get_major().unwrap_or_default();
            let mut found = false;
            for (_, label) in &mut ticks {
                if !label.empty_tick() {
                    self.tick_label.apply(label, "axis.tick_label")?;
                    found = true;
                }
            }
            if !found && !self.tick_label.is_empty() {
                return Err(invalid("missing exact tick labels for style"));
            }
            if found {
                axis = axis.major(MajorTicks::exact(ticks));
            }
        }
        Ok(axis)
    }
}
