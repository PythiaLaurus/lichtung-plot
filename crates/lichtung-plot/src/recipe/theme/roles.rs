//! Write the changed branches of a role tree. Presence of a leaf in the
//! declaration, even at its current value, is an edit. Children are decoded
//! against the selected base before applying the edits as one transaction.

use super::{
    default_field, field, grammar, record, retained, table, BandFillRoles, Base, BodyFillRoles,
    CellMarkRoles, Codec, ColorScales, Component, ConnectorStrokeRoles, CurveStrokeRoles,
    DataFillTheme, DataLineRoles, DataLineTheme, DataOutlineTheme, DensityFillRoles, Encode,
    FillRoles, FixedFillTheme, InlineTable, Item, MarkTheme, NeutralPaintRoles, OutlineTheme,
    PointOutlineTheme, PointRadii, PointRoles, PointTheme, ReferenceStrokeRoles, Result, Schema,
    SizedPointTheme, Source, StrokeRoles, StrokeTheme, SummaryStrokeRoles, SupplementalPointTheme,
    TryEncode, Value, Writer,
};
use crate::recipe::codec::{inherited_getter, record_required};

macro_rules! group {
    ($ty:ty { $($key:ident => $get:ident [borrow]),+ $(,)? }) => {
        impl $ty {
            fn relative(&self, parent: Option<&Self>, mut writer: Writer<'_>) -> Result<Value> {
                let mut result = InlineTable::new();
                $(
                    let inherited = parent.map(Self::$get);
                    if inherited != Some(self.$get()) {
                        result.insert(stringify!($key), self.$get().relative(inherited, writer.as_deref_mut())
                            .map_err(|e| e.with_prefix(stringify!($key)))?);
                    }
                )+
                Ok(result.into())
            }
        }
        record!(@read new; $ty { $($key => $get [borrow]),+ });
    };
}

macro_rules! role {
    (@write $this:ident, $parent:ident, $writer:ident, $result:ident, $key:ident, $get:ident, borrow child) => {
        let inherited = $parent.map(Self::$get);
        if inherited != Some($this.$get()) {
            $result.insert(stringify!($key), $this.$get().relative(inherited, $writer.as_deref_mut())
                .map_err(|e| e.with_prefix(stringify!($key)))?);
        }
    };
    (@write $this:ident, $parent:ident, $writer:ident, $result:ident, $key:ident, $get:ident, borrow value) => {
        if $parent.map(Self::$get) != Some($this.$get()) {
            $result.insert(stringify!($key), $this.$get().encode());
        }
    };
    (@write $this:ident, $parent:ident, $writer:ident, $result:ident, $key:ident, $get:ident, optional) => {
        if $this.origins.$key.is_none() {
            let item = match $this.$get() {
                None => false.into(),
                Some(value) => value.relative($parent.and_then(Self::$get), $writer.as_deref_mut())?,
            };
            $result.insert(stringify!($key), item);
        }
    };
    (@write $this:ident, $parent:ident, $writer:ident, $result:ident, $key:ident, $get:ident, $mode:ident) => {
        if $this.origins.$key.is_none() {
            $result.insert(stringify!($key), $this.$get().encode_field($writer.as_deref_mut(), stringify!($key))?);
        }
    };
    (@source $this:ident, $parent:ident, $key:ident, $nested:ident) => { (None, None) };
    (@source $this:ident, $parent:ident, $key:ident) => {
        ($this.origins.$key, $parent.and_then(|p| p.origins.$key))
    };
    (@component sized) => { const SIZED: bool = true; };
    (@component line) => {
        const SIZED: bool = true;
        const SEPARATE_SIZE: bool = true;
        fn resize_from(&mut self, other: &Self) -> Result<()> {
            self.inherit_width(other);
            Ok(())
        }
    };
    (@component pen) => {
        const SIZED: bool = true;
        const PEN: bool = true;
    };
    (@component fill) => {
        role!(@component sized);
        fn inherited_size(&self) -> Option<Source> {
            self.origins.outline?;
            self.get_outline()?.pen_source()
        }
    };
    (@component cells) => {
        role!(@component sized);
        fn inherited_size(&self) -> Option<Source> {
            self.origins.missing_key_outline?;
            self.get_missing_key_outline()?.pen_source()
        }
    };
    (@component marks) => {
        role!(@component sized);
        fn inherited_size(&self) -> Option<Source> {
            self.origins.accents?;
            // Compact a complete set of transferred reading sizes. Child
            // roles still compare their exact sources with this baseline.
            let scatter = self.get_points().get_radii().origins.scatter;
            let width = self.get_data_lines().get_series_line().origins.width;
            match (scatter, width) {
                (Some(Source::Reading(_, a, _)), Some(Source::Reading(_, b, _))) if a == b => scatter,
                (Some(Source::Preset(..)), Some(Source::Preset(..))) => scatter,
                _ => None,
            }
        }
    };
    (@component) => {};
    (@schema $shape:ident, pen) => { Base::outline_schema($shape, &["color"]) };
    (@schema $shape:ident, $($kind:ident)?) => { $shape };
    (@construct $fields:ident, $base:ident, $spec:ident, pen; $($rest:tt)*) => {
        if let Some((width, source)) = $spec.and_then(Base::pen).filter(|_| $base.is_none() && !$fields.contains_key("width")) {
            let mut value = Self::new(field($fields, "color", None)?, width)?;
            value.origins.width = Some(source);
            Ok(value)
        } else {
            role!(@construct $fields, $base, $spec, ; $($rest)*)
        }
    };
    (@construct $fields:ident, $base:ident, $spec:ident, $($kind:ident)?; $($key:ident => $get:ident [$mode:ident]),+) => {
        if let Some(original) = &$base {
            $(let $key = if $fields.contains_key(stringify!($key)) {
                Some(field($fields, stringify!($key), default_field!($base,$get,$mode))?)
            } else { None };)+
            original.clone().copy_with($($key),+)
        } else {
            Self::new($(field($fields,stringify!($key),default_field!($base,$get,$mode))?),+)
        }
    };
    ($ty:ty $(, $kind:ident)? { $($key:ident => $get:ident [$mode:ident $($nested:ident)?]),+ $(,)? }) => {
        impl Component for $ty { role!(@component $($kind)?); }
        impl $ty {
            pub(super) fn relative(&self, parent: Option<&Self>, mut writer: Writer<'_>) -> Result<Value> {
                let mut result = InlineTable::new();
                let spec = Base::relative(self, parent, &[$(role!(@source self, parent, $key $(,$nested)?)),+]);
                let selected;
                let _selected_parent = if let Some(spec) = spec {
                    result.insert("base", spec.encode::<Self>());
                    selected = spec.select::<Self>()?;
                    selected.as_ref()
                } else { parent };
                $(role!(@write self, _selected_parent, writer, result, $key, $get, $mode $($nested)?);)+
                Ok(result.into())
            }
        }
        impl Codec for $ty {
            fn schema(ctx: &mut Schema) -> serde_json::Value {
                let required = [$((stringify!($key),record_required!($mode)),)+]
                    .into_iter().filter_map(|(key,required)|required.then_some(key)).collect::<Vec<_>>();
                grammar::with(Self::schema_with_default(ctx),
                    grammar::any_of([grammar::required(&["base"]),grammar::required(&required)]))
            }
            fn schema_with_default(ctx: &mut Schema) -> serde_json::Value {
                ctx.named(&format!("Inherited<{}>",std::any::type_name::<Self>()), |ctx|{
                    let shape = grammar::object([("base", Base::schema::<Self>(ctx)),
                        $((stringify!($key), inherited_getter!(ctx,Self::$get,$mode)),)+], &[]);
                    role!(@schema shape, $($kind)?)
                })
            }
            fn decode(item: &Item, base: Option<Self>) -> Result<Self> {
                let fields = table(item, &["base",$(stringify!($key)),+])?;
                let spec = fields.get("base").map(Base::decode::<Self>).transpose()?;
                let base = if let Some(spec) = spec { spec.select::<Self>()? } else { base };
                role!(@construct fields, base, spec, $($kind)?; $($key => $get [$mode]),+)
            }
        }
    };
}

impl TryEncode for StrokeTheme {
    fn try_encode(&self, writer: Writer<'_>) -> Result<Value> {
        self.relative(None, writer)
    }
}

impl Encode for OutlineTheme {
    fn encode(&self) -> Value {
        self.relative(None, None).expect("validated static outline")
    }
}

impl Encode for PointOutlineTheme {
    fn encode(&self) -> Value {
        self.relative(None, None)
            .expect("validated static point outline")
    }
}

impl OutlineTheme {
    fn pen_source(&self) -> Option<Source> {
        self.origins.width
    }
}

impl Component for DataOutlineTheme {
    const SIZED: bool = true;
    const PEN: bool = true;
}

impl DataOutlineTheme {
    fn pen_source(&self) -> Option<Source> {
        self.fixed_stroke()
            .and_then(OutlineTheme::pen_source)
            .or(self.width_source)
    }

    fn relative(&self, parent: Option<&Self>, writer: Writer<'_>) -> Result<Value> {
        let mut value = InlineTable::new();
        if let Some(outline) = self.fixed_stroke() {
            value.insert("kind", Value::from("fixed"));
            value.insert(
                "stroke",
                outline.relative(parent.and_then(Self::fixed_stroke), writer)?,
            );
        } else {
            value.insert("kind", Value::from("mapped"));
            let fields = [
                (self.width_source, parent.and_then(|p| p.width_source)),
                (self.alpha_source, parent.and_then(|p| p.alpha_source)),
            ];
            if let Some(spec) = Base::relative(self, parent, &fields) {
                value.insert("base", spec.encode::<Self>());
            }
            if self.width_source.is_none() {
                value.insert(
                    "width",
                    self.mapped_width().expect("mapped outline").encode(),
                );
            }
            if self.alpha_source.is_none() {
                value.insert(
                    "alpha",
                    self.mapped_alpha().expect("mapped outline").encode(),
                );
            }
        }
        Ok(value.into())
    }
}

role!(ColorScales {
    qualitative => get_qualitative [borrow],
    sequential => get_sequential [borrow],
    diverging => get_diverging [borrow],
});

role!(SizedPointTheme, sized {
    appearance => get_appearance [borrow child],
    radius => get_radius [copy],
});

role!(SupplementalPointTheme, sized {
    radius => get_radius [copy],
    fill_alpha => get_fill_alpha [copy],
});

role!(PointRadii, sized {
    scatter => get_scatter [copy],
    path => get_path [copy],
    trajectory => get_trajectory [copy],
    regression => get_regression [copy],
    qq => get_qq [copy],
    marginal => get_marginal [copy],
    matrix => get_matrix [copy],
    interval_estimate => get_interval_estimate [copy],
    dumbbell => get_dumbbell [copy],
    interaction => get_interaction [copy],
    beeswarm => get_beeswarm [copy],
    box_flier => get_box_flier [copy],
});

group!(PointRoles {
    primary => get_primary [borrow],
    raw_overlay => get_raw_overlay [borrow],
    mandatory_strip => get_mandatory_strip [borrow],
    radii => get_radii [borrow],
    supplemental => get_supplemental [borrow],
});

group!(BodyFillRoles {
    bar_body => get_bar_body [borrow],
    box_body => get_box_body [borrow],
    violin_body => get_violin_body [borrow],
    inner_summary => get_inner_summary [borrow],
    histogram_bin => get_histogram_bin [borrow],
    waterfall_bar => get_waterfall_bar [borrow],
});

group!(BandFillRoles {
    line_band => get_line_band [borrow],
    regression_band => get_regression_band [borrow],
});

group!(DensityFillRoles {
    density_area => get_density_area [borrow],
    marginal_density => get_marginal_density [borrow],
    matrix_density => get_matrix_density [borrow],
});

group!(FillRoles {
    bodies => get_bodies [borrow],
    bands => get_bands [borrow],
    densities => get_densities [borrow],
});

group!(DataLineRoles {
    series_line => get_series_line [borrow],
    path_line => get_path_line [borrow],
    density_line => get_density_line [borrow],
    interaction_interval => get_interaction_interval [borrow],
    interaction_connector => get_interaction_connector [borrow],
});

role!(NeutralPaintRoles {
    path => get_path [copy],
    box_flier => get_box_flier [copy],
});

group!(ReferenceStrokeRoles {
    bar_zero => get_bar_zero [borrow],
    waterfall_reference => get_waterfall_reference [borrow],
    beeswarm_reference => get_beeswarm_reference [borrow],
    point_interval_reference => get_point_interval_reference [borrow],
    estimate_reference => get_estimate_reference [borrow],
    qq_reference => get_qq_reference [borrow],
});

group!(ConnectorStrokeRoles {
    waterfall_connector => get_waterfall_connector [borrow],
    dumbbell_connector => get_dumbbell_connector [borrow],
});

group!(SummaryStrokeRoles {
    uncertainty => get_uncertainty [borrow],
    summary => get_summary [borrow],
    estimate_interval => get_estimate_interval [borrow],
    median => get_median [borrow],
});

group!(CurveStrokeRoles {
    histogram_curve => get_histogram_curve [borrow],
    histogram_rug => get_histogram_rug [borrow],
    regression_fit => get_regression_fit [borrow],
});

group!(StrokeRoles {
    references => get_references [borrow],
    connectors => get_connectors [borrow],
    summaries => get_summaries [borrow],
    curves => get_curves [borrow],
});

role!(CellMarkRoles, cells {
    fill_alpha => get_fill_alpha [copy],
    cell_outline => get_cell_outline [optional],
    missing_fill => get_missing_fill [copy],
    missing_row_outline => get_missing_row_outline [optional],
    missing_key_outline => get_missing_key_outline [optional],
    missing_cross => get_missing_cross [borrow child],
    missing_cross_inset => get_missing_cross_inset [borrow value],
});

role!(MarkTheme, marks {
    accents => get_accents [borrow],
    points => get_points [borrow child],
    fills => get_fills [borrow child],
    data_lines => get_data_lines [borrow child],
    neutral_paints => get_neutral_paints [borrow child],
    strokes => get_strokes [borrow child],
    cells => get_cells [borrow child],
    extents => get_extents [borrow value],
});

role!(StrokeTheme, line {
    color => get_color [copy],
    width => get_width [copy],
    pattern => get_pattern [copy],
});

role!(OutlineTheme, pen {
    color => get_color [copy],
    width => get_width [copy],
});

role!(PointOutlineTheme {
    color => get_color [copy],
    width_ratio => get_width_ratio [borrow],
});

role!(DataFillTheme, fill {
    fill_alpha => get_fill_alpha [copy],
    outline => get_outline [optional],
});

role!(FixedFillTheme, fill {
    color => get_color [copy],
    outline => get_outline [optional],
});

role!(PointTheme {
    fill_alpha => get_fill_alpha [copy],
    shape => get_shape [copy],
    outline => get_outline [optional],
});

role!(DataLineTheme, line {
    width => get_width [copy],
    alpha => get_alpha [copy],
    pattern => get_pattern [copy],
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        theme::{mark::Role, origin::Preset, ReadingContext},
        Theme,
    };

    #[test]
    fn band_origin_follows_the_component_across_roles_and_presets() -> Result<()> {
        let target = Theme::nature();
        let bands = target.marks().get_fills().get_bands();
        for source in [Theme::nature(), Theme::science()] {
            let donor = source.marks().get_fills().get_bands().get_line_band();
            let changed = bands.clone().regression_band(donor.clone())?;
            let encoded = Item::Value(changed.relative(Some(bands), None)?);
            let moved = encoded.get("regression_band").unwrap();
            assert_eq!(
                moved.get("base").unwrap().get("role").unwrap().as_str(),
                Some("line_band")
            );
            assert!(moved.get("fill_alpha").is_none());
            assert!(encoded.get("line_band").is_none());
            let replay = BandFillRoles::decode(&encoded, Some(bands.clone()))?;
            assert_eq!(replay, changed);
            assert_eq!(
                replay.get_regression_band().get_fill_alpha().to_bits(),
                (46.0_f64 / 255.).to_bits()
            );
            assert_eq!(
                bands.get_regression_band().get_fill_alpha().to_bits(),
                (64.0_f64 / 255.).to_bits()
            );
        }
        Ok(())
    }

    #[test]
    fn supplied_defaults_and_disabled_outlines_are_edits() -> Result<()> {
        let theme = Theme::science();
        let point = theme.marks().get_points().get_primary();
        let updated = point
            .clone()
            .copy_with(Some(point.get_fill_alpha()), None, Some(None))?;
        assert_ne!(&updated, point);
        assert_eq!(updated.origins.shape, point.origins.shape);
        let encoded = Item::Value(updated.relative(Some(point), None)?);
        assert_eq!(encoded.get("outline").unwrap().as_bool(), Some(false));
        assert!(encoded.get("fill_alpha").is_some());
        assert!(encoded.get("shape").is_none());
        assert!(encoded.get("base").is_none());
        assert_eq!(PointTheme::decode(&encoded, Some(point.clone()))?, updated);
        let colors = theme.color_scales();
        let locked = colors
            .clone()
            .qualitative(colors.get_qualitative().clone())?;
        assert_ne!(&locked, colors);
        assert_eq!(locked.origins.diverging, colors.origins.diverging);
        assert_eq!(locked.origins.sequential, colors.origins.sequential);
        let marks = theme.marks();
        assert_ne!(&marks.clone().accents(marks.get_accents().clone())?, marks);
        Ok(())
    }

    #[test]
    fn transferring_radii_requires_a_base_only_on_the_radii() -> Result<()> {
        let target = Theme::nature();
        let marks = target.marks();
        let donor = Theme::chi();
        let radii = donor.marks().get_points().get_radii();
        let points = marks.get_points().clone().radii(radii.clone())?;
        let edited = marks.clone().points(points)?;
        let encoded = Item::Value(edited.relative(Some(marks), None)?);
        assert!(encoded.get("base").is_none());
        let points = encoded.get("points").unwrap();
        assert!(points.get("base").is_none());
        let base = points.get("radii").unwrap().get("base").unwrap();
        assert_eq!(base.get("preset").unwrap().as_str(), Some("chi"));
        assert_eq!(MarkTheme::decode(&encoded, Some(marks.clone()))?, edited);
        Ok(())
    }

    #[test]
    fn reading_replaces_only_dimension_sources_after_a_move() -> Result<()> {
        let original = Theme::chi();
        let marks = original.marks();
        let data = marks.get_data_lines();
        let path = data.get_path_line().clone().width(3.)?;
        let moved = data.clone().series_line(path.clone())?;
        let resized = original
            .customize()
            .marks(marks.clone().data_lines(moved)?)
            .build()?
            .for_reading(ReadingContext::Poster)?;
        let line = resized.marks().get_data_lines().get_series_line();
        assert_eq!(
            line.origins.width,
            Some(Source::Reading(
                Preset::Chi,
                ReadingContext::Poster,
                Role::SeriesLine
            ))
        );
        assert_eq!(line.origins.pattern, path.origins.pattern);
        assert_eq!(line.origins.alpha, path.origins.alpha);
        let encoded = resized.try_encode(None)?;
        assert_eq!(Theme::decode(&Item::Value(encoded), None)?, resized);
        let modified = line.clone().width(line.get_width())?;
        let diff = modified.relative(Some(line), None)?;
        assert_eq!(diff.as_inline_table().unwrap().len(), 1);
        assert!(diff.as_inline_table().unwrap().contains_key("width"));
        Ok(())
    }
}
