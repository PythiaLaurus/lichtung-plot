//! Sparse original-key draw roles and occurrence-local appearance.
use super::super::{installed_slots, Member};
use super::{
    array_items, copy_fields, draw_schema, field, grammar, invalid, operation, plot, project_draw,
    project_existing_style, Arc, Array, BoundDraw, Canvas, Codec, Draw, FacetCell, InlineTable,
    Item, PlotStyle, Result, Schema, TableLike, Theme, TryEncode, Value,
};
use crate::{
    builder::recipe::{mounted::ThemeEdit, overrides, style::GuideAppearance},
    canvas::faceted::style::controls,
    elements::{ElementKind, ElementRole, GuideSpec, PlotTextAnnotation},
    recipe::style::ProseStyle,
};

const ANNOTATION: &[grammar::Field] = &[
    grammar::custom("guide", false, |ctx| {
        grammar::record(ctx, plot::STYLE_GUIDE)
    }),
    grammar::optional::<ProseStyle>("text"),
    grammar::optional::<ProseStyle>("tag"),
];
const EDIT: &[grammar::Field] = &[
    grammar::mandatory::<FacetCell>("facet"),
    grammar::custom("plot", false, |ctx| plot::schema(ctx, false)),
    grammar::custom("replace", false, draw_schema),
    grammar::custom("overlay", false, |ctx| grammar::array(draw_schema(ctx))),
    grammar::optional::<Option<Theme>>("theme"),
    controls::AXES,
    controls::REGIONS,
    controls::OVERRIDES,
    grammar::custom("annotations", false, |ctx| {
        grammar::array(grammar::with(
            grammar::record(ctx, ANNOTATION),
            grammar::exclusive(&["guide", "text", "tag"]),
        ))
    }),
];
pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    grammar::array(grammar::with(
        grammar::record(ctx, EDIT),
        serde_json::json!({"minProperties":2,"not":{"required":["plot","replace"]}}),
    ))
}

pub(super) fn project(source: &dyn TableLike) -> Result<Option<Value>> {
    let mut fields = InlineTable::new();
    copy_fields(source, &mut fields, &["theme"])?;
    if source.contains_key("inherit") {
        fields.insert("theme", false.into());
    }
    if let Some(plot) = source.get("plot") {
        fields.insert("plot", plot::project(plot, None, false)?);
    }
    if let Some(draw) = source.get("replace") {
        fields.insert("replace", project_draw(draw)?);
    }
    if let Some(items) = source.get("overlay") {
        let mut overlays = Array::new();
        for item in array_items(items)? {
            overlays.push(project_draw(item)?);
        }
        if !overlays.is_empty() {
            fields.insert("overlay", overlays.into());
        }
    }
    controls::project_axes(source, "axes", &mut fields)?;
    controls::project(source, &mut fields)?;
    if let Some(items) = source.get("annotations") {
        let mut notes = Array::new();
        for item in array_items(items)? {
            let mut note = InlineTable::new();
            if item.get("text").is_some() {
                let text = PlotTextAnnotation::decode(item, None)?;
                note.insert(
                    if text.is_panel_tag() { "tag" } else { "text" },
                    ProseStyle::capture(text.get_text())?.try_encode(None)?,
                );
            } else {
                note.insert(
                    "guide",
                    GuideAppearance::capture(&GuideSpec::decode(item, None)?)?,
                );
            }
            notes.push(Value::from(note));
        }
        if !notes.is_empty() {
            fields.insert("annotations", notes.into());
        }
    }
    if let Some(value) = overrides::project_mounted_properties(source)? {
        fields.insert("element_overrides", value);
    }
    if fields.is_empty() {
        return Ok(None);
    }
    copy_fields(source, &mut fields, &["facet"])?;
    Ok(Some(fields.into()))
}

enum Note {
    Guide(GuideAppearance),
    Text(bool, ProseStyle),
}

#[derive(Default)]
pub(super) struct Edit {
    plot: Option<(Item, Box<PlotStyle>)>,
    replace: Option<Draw>,
    overlays: Vec<Draw>,
    theme: ThemeEdit,
    notes: Vec<Note>,
    axes: Vec<controls::AxisStyle>,
    regions: Vec<controls::Region>,
    overrides: Vec<overrides::PortableOverrideEntry>,
}

impl Edit {
    pub(super) fn read(item: &Item) -> Result<(FacetCell, Self)> {
        let row = grammar::record_fields(item, EDIT)?;
        let key = field(row, "facet", None)?;
        if row.len() == 1 || row.contains_key("plot") && row.contains_key("replace") {
            return Err(invalid("empty or conflicting mapped style roles"));
        }
        let plot = row
            .get("plot")
            .map(|p| {
                Ok::<_, crate::Error>((
                    p.clone(),
                    Box::new(PlotStyle::read(p, "map.edits.plot", false)?),
                ))
            })
            .transpose()?;
        let replace = row
            .get("replace")
            .map(|d| Draw::read(d, "map.edits.replace"))
            .transpose()?;
        let mut overlays = Vec::new();
        if let Some(items) = row.get("overlay") {
            for item in array_items(items)? {
                overlays.push(Draw::read(item, "map.edits.overlay")?);
            }
        }
        let mut notes = Vec::new();
        if let Some(items) = row.get("annotations") {
            for item in array_items(items)? {
                let note = grammar::record_fields(item, ANNOTATION)?;
                if note.len() != 1 {
                    return Err(invalid("expected one mapped annotation role"));
                }
                notes.push(if let Some(guide) = note.get("guide") {
                    Note::Guide(GuideAppearance::read(guide)?)
                } else {
                    let tag = note.contains_key("tag");
                    Note::Text(tag, field(note, if tag { "tag" } else { "text" }, None)?)
                });
            }
        }
        Ok((
            key,
            Self {
                plot,
                replace,
                overlays,
                notes,
                axes: controls::axes(row)?,
                regions: controls::read(row)?,
                theme: row
                    .get("theme")
                    .map(|v| {
                        Option::<Theme>::decode(v, None).map(|t| ThemeEdit::Set(t.map(Arc::new)))
                    })
                    .transpose()?
                    .unwrap_or_default(),
                overrides: row
                    .get("element_overrides")
                    .map(|v| overrides::decode_element_overrides(v, true))
                    .transpose()?
                    .unwrap_or_default(),
            },
        ))
    }

    pub(super) fn selected(&self, key: &FacetCell, map: &super::Style) -> Result<InlineTable> {
        if !self.notes.is_empty()
            || !self.axes.is_empty()
            || !self.regions.is_empty()
            || !self.overlays.is_empty()
            || !self.overrides.is_empty()
        {
            return Err(invalid(
                "map.edits: occurrence controls require the mapped style owner",
            ));
        }
        let style = if let Some((plot, _)) = &self.plot {
            plot
        } else {
            let total = |k: &crate::layout::FacetKey| {
                k.is_total()
                    || k.get_nested()
                        .is_some_and(|levels| levels.iter().any(crate::layout::FacetKey::is_total))
            };
            let draw = if let Some(draw) = &self.replace {
                draw
            } else if key.single_level().is_some_and(total)
                || key.grid_levels().is_some_and(|(r, c)| total(r) || total(c))
            {
                match map.margins.as_slice() {
                    [margin] => margin.draw.as_ref().unwrap_or(&map.draw),
                    [_, _, ..] if map.margins.iter().all(|m| m.draw.is_none()) => &map.draw,
                    _ => {
                        return Err(invalid(
                            "map.edits: no unique subtotal draw for selected key",
                        ))
                    }
                }
            } else {
                &map.draw
            };
            if !draw.regions.is_empty() {
                return Err(invalid(
                    "map.edits: regional draws require the mapped owner",
                ));
            }
            draw.appearance.item().as_ref()
        };
        let mut fields = project_existing_style(style, None, false)?;
        if let ThemeEdit::Set(theme) = &self.theme {
            fields.remove("theme");
            if let Some(theme) = theme {
                fields.insert("theme", theme.try_encode(None)?);
            }
        }
        Ok(fields)
    }

    pub(super) fn apply(
        self,
        canvas: &mut Canvas,
        index: usize,
        member: &mut Member,
        rule: (&Arc<BoundDraw>, &Arc<BoundDraw>, &Draw),
        inputs: &crate::data::PanelInputs,
    ) -> Result<()> {
        let (old, new, default) = rule;
        let key = &member.group.cell;
        let path = format!("faceted.map.edits[{key:?}]");
        let (primary, regions) = match (&mut member.primary, self.plot, &self.replace) {
            (None, Some((_, style)), None) => (*style, [].as_slice()),
            (Some(rule), None, None) if Arc::ptr_eq(rule, old) => {
                rule.clone_from(new);
                (default.plot()?, default.regions.as_slice())
            }
            (Some(rule), None, Some(style)) if !Arc::ptr_eq(rule, old) => {
                style.apply_primary(rule, &format!("{path}.replace"), inputs, &member.group)?;
                (style.plot()?, style.regions.as_slice())
            }
            _ => {
                return Err(invalid(
                    "expected matching default, replacement or detached facet draw",
                ))
            }
        };
        let placements = Arc::make_mut(&mut canvas.placements);
        let (plot, owner) = placements.facet_edit(index);
        primary.apply_mounted(plot, Some(key))?;
        if let Some(rule) = &member.primary {
            super::regions::apply(plot, &rule.draw, regions)?;
        }
        if let ThemeEdit::Set(theme) = self.theme {
            owner.root.set_theme(plot, theme);
        } else {
            owner.root.theme = false;
        }
        controls::apply_axes(self.axes, plot, &owner.root)?;
        let installed = installed_slots(plot)?;
        let mut styles = self.overlays.into_iter();
        for (i, overlay) in member.overlays.iter_mut().enumerate() {
            operation::check()?;
            if !overlay.slots.iter().any(|slot| installed.contains(slot)) {
                continue;
            }
            let style = styles
                .next()
                .ok_or_else(|| invalid("missing mapped overlay style"))?;
            let scope = format!("{path}.overlay[{i}]");
            style.apply(&mut overlay.draw, &scope)?;
            apply_overlay(plot, &member.group, inputs, overlay, &style.appearance)
                .map_err(|e| e.with_prefix(&scope))?;
        }
        if styles.next().is_some() {
            return Err(invalid("missing mapped overlay draw"));
        }
        let mut notes = plot
            .payload_mut()
            .added_layers
            .iter_mut()
            .filter(|e| owner.owns_annotation(e.slot));
        for note in self.notes {
            let layer = notes
                .next()
                .and_then(crate::builder::AddedLayerEntry::as_authored_mut)
                .ok_or_else(|| invalid("missing mapped annotation"))?;
            let [el] = layer.elements.as_mut_slice() else {
                return Err(invalid("expected one mapped annotation"));
            };
            match note {
                Note::Guide(style) => {
                    let ElementKind::Guide { guide } = &mut el.kind else {
                        return Err(invalid("expected mapped guide"));
                    };
                    style.apply(guide)?;
                }
                Note::Text(tag, style) if tag == (el.role() == ElementRole::PanelTag) => {
                    style.apply(
                        el.kind
                            .declared_text_mut()
                            .ok_or_else(|| invalid("missing mapped annotation text"))?,
                        "annotations",
                    )?;
                }
                Note::Text(..) => return Err(invalid("incompatible mapped annotation role")),
            }
        }
        if !self.overrides.is_empty() {
            crate::recipe::style::with_style_resolver(|resolver| {
                crate::canvas::faceted::recipe::regions::apply_properties(
                    plot,
                    owner,
                    &crate::layout::PanelPath::root(),
                    self.overrides,
                    resolver,
                )
            })?;
        }
        controls::apply(self.regions, canvas, index)
    }
}

// A draw can contribute a primary plus multiple annotations in arbitrary
// draw order. Use the receiver's own installation order, including gaps left
// by removals. Only visual properties cross into the live occurrences.
fn apply_overlay(
    plot: &mut crate::builder::PlotDescription,
    group: &crate::spec::FacetMembers,
    inputs: &crate::data::PanelInputs,
    overlay: &super::super::Append,
    template: &super::StyleTemplate,
) -> Result<()> {
    use crate::builder::AddedLayerContent;
    let bound = &overlay.draw;
    bound.draw.reject_function("map.overlay")?;
    let source = bound.generate(inputs, group)?;
    let batch = crate::elements::overlay::build_overlay_entries(
        plot,
        source.description(),
        &crate::elements::Overlay::default(),
        0,
    )?;
    if batch.items.len() != overlay.slots.len() {
        return Err(invalid("mapped overlay changed its contribution count"));
    }
    for (&slot, (content, primary)) in overlay.slots.iter().zip(batch.items) {
        operation::check()?;
        let Some(entry) = plot
            .payload_mut()
            .added_layers
            .iter_mut()
            .find(|e| e.slot == slot)
        else {
            continue;
        };
        match (content, &mut entry.content) {
            (AddedLayerContent::Scientific(source), AddedLayerContent::Scientific(target)) => {
                let appearance = Item::Value(source.source.capture_style(false)?);
                template
                    .overlay(&appearance, primary)?
                    .apply(&mut target.source)?;
                target.visible = target.source.primary_visible_spec();
            }
            (AddedLayerContent::Authored(source), AddedLayerContent::Authored(target)) => {
                if let ([from], [to]) = (source.elements.as_slice(), target.elements.as_mut_slice())
                {
                    if let (Some(guide), ElementKind::Guide { guide: dest }) =
                        (from.get_guide(), &mut to.kind)
                    {
                        GuideAppearance::read(&Item::Value(GuideAppearance::capture(guide)?))?
                            .apply(dest)?;
                    } else if let (Some(text), Some(dest)) =
                        (from.kind.declared_text(), to.kind.declared_text_mut())
                    {
                        ProseStyle::capture(text)?.apply(dest, "map.overlay.text")?;
                    }
                }
            }
            _ => return Err(invalid("mapped overlay changed its layer role")),
        }
    }
    Ok(())
}
