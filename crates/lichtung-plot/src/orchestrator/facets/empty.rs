//! Layout-only intersections. No row selection, plot registration or projection.
use super::{panel_appearance, rendering};
use crate::builder::PlotDescription;
use crate::data::source::{collect_source, copy_source_string, reserve_source};
use crate::layout::{
    AddressRole, FacetCell, FacetEmpty, LayoutNode, LayoutRole, PanelPath, PixelRect, Rect, RectRef,
};
use crate::orchestrator::elements_draw::empty_notes;
use crate::orchestrator::root::{FacetProducer, GridSlot, PreparedFacetTopology};
use crate::text::TextRequestContext;
use crate::theme::ResolvedTheme;
use crate::{Error, Result};

pub(crate) struct EmptyCell {
    pub(super) slot: GridSlot,
    key: FacetCell,
    pub(super) label: FacetCell,
    appearance: Option<Box<ResolvedTheme>>,
    notes: Vec<empty_notes::Note>,
}

pub(crate) struct MeasuredCell {
    pub slot: GridSlot,
    pub path: PanelPath,
    pub rect: PixelRect,
    pub surface: crate::Color,
    pub strips: Vec<rendering::FacetStripText>,
    pub layer: String,
    pub annotations: Option<Box<crate::layout::interior::SelectedAnnotationPlan>>,
}

// The complete grid must fit physical addresses and the simultaneously
// live topology, measurement, rectangles and report before any expansion.
pub(crate) fn check_capacity(count: usize) -> Result<()> {
    crate::operation::checkpoint()?;
    u32::try_from(count)
        .map_err(|_| Error::Data("FacetEmpty::Keep grid exceeds facet address capacity".into()))?;
    std::alloc::Layout::array::<(EmptyCell, MeasuredCell, PixelRect, LayoutNode)>(count)
        .map_err(|_| Error::Data("FacetEmpty::Keep grid layout capacity overflow".into()))?;
    Ok(())
}

fn levels<'a>(
    values: &'a crate::CategoryValues,
    ranks: Option<&[usize]>,
) -> Result<Vec<(crate::data::RawKey, &'a str)>> {
    let mut codes = collect_source((0..values.levels().len()).map(Ok))?;
    if let Some(ranks) = ranks {
        for (code, &rank) in ranks.iter().enumerate() {
            crate::operation::check()?;
            codes[rank] = code;
        }
    }
    let keys = values.level_keys()?;
    collect_source(
        codes
            .into_iter()
            .map(|code| Ok((keys[code].clone(), values.levels()[code].as_str()))),
    )
}

pub(super) fn prepare(
    source: &PlotDescription,
    parent: &ResolvedTheme,
    producers: &[FacetProducer],
    themes: &mut std::collections::HashMap<&FacetCell, &crate::Theme>,
) -> Result<Vec<EmptyCell>> {
    let spec = source.facet_spec().expect("facet partition");
    let (Some(row), Some(column), FacetEmpty::Keep) =
        (spec.row_values(), spec.column_values(), spec.get_empty())
    else {
        return Ok(Vec::new());
    };
    let count = row
        .levels()
        .len()
        .checked_mul(column.levels().len())
        .ok_or_else(|| Error::Data("facet grid overflow".into()))?;
    let mut empty = Vec::new();
    if count == producers.len() {
        return Ok(empty);
    }
    reserve_source(&mut empty, count - producers.len())?;
    let [ranks, columns] = spec.display_ranks();
    let rows = levels(row, ranks)?;
    let columns = levels(column, columns)?;
    let mut explicit = empty_notes::Explicit::new(source)?;
    let mut occupied = producers.iter().peekable();
    for slot in 0..count {
        if slot.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        if occupied.next_if(|(index, _)| index.0 == slot).is_some() {
            continue;
        }
        let (r, r_label) = &rows[slot / columns.len()];
        let (c, c_label) = &columns[slot % columns.len()];
        let key = FacetCell::grid(r.clone(), c.clone());
        let appearance = themes
            .remove(&key)
            .map(|theme| panel_appearance(source, parent, Some(theme)).map(Box::new))
            .transpose()?;
        let notes = explicit.select(source, &key, appearance.as_deref().unwrap_or(parent))?;
        empty.push(EmptyCell {
            slot: GridSlot(slot),
            key,
            label: FacetCell::grid(copy_source_string(r_label)?, copy_source_string(c_label)?),
            appearance,
            notes,
        });
    }
    Ok(empty)
}

impl EmptyCell {
    pub(super) fn theme<'a>(&'a self, topology: &'a PreparedFacetTopology) -> &'a ResolvedTheme {
        self.appearance.as_deref().unwrap_or(&topology.appearance)
    }

    pub(super) fn minimum(
        &self,
        source: &PlotDescription,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<(f64, f64)> {
        let (hard, _) = rendering::strip_widths(source, &self.label, theme)?;
        let width = crate::theme::composition::hard(
            &theme
                .facet_strip_lengths()?
                .padding
                .horizontal()
                .add_pixels(hard)?,
        )?;
        Ok((width, 0.))
    }
}

impl PreparedFacetTopology {
    fn empty_address(&self, index: usize) -> Result<crate::layout::ComponentAddress> {
        self.address.child(
            AddressRole::FacetCell,
            u32::try_from(self.producers.len() + index)
                .map_err(|_| Error::Render("facet address overflow".into()))?,
        )
    }

    pub(crate) fn append_empty_requirements(
        &self,
        source: &PlotDescription,
        theme: &TextRequestContext<'_, '_>,
        requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<()> {
        for (index, cell) in self.empty.iter().enumerate() {
            crate::operation::check()?;
            let address = self.empty_address(index)?;
            let local = TextRequestContext::new(cell.theme(self), theme.text);
            for note in &cell.notes {
                note.census(&address, local.theme, requirements, stage)?;
            }
            for (part, label) in rendering::strip_sources(source, &cell.label, &local)?
                .iter()
                .enumerate()
            {
                crate::layout::PreparedTextRequirement::push_authored(
                    requirements,
                    address.child(
                        AddressRole::FacetHeader,
                        u32::try_from(part)
                            .map_err(|_| Error::Render("facet strip address overflow".into()))?,
                    )?,
                    crate::layout::PreparedTextRole::Header,
                    Some(label),
                    &local.typography.composition.facet_header,
                    false,
                    Some(stage),
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn measure_empty(
        &self,
        destination: empty_notes::Destination<'_>,
        rects: &[PixelRect],
        theme: &TextRequestContext<'_, '_>,
    ) -> std::result::Result<Vec<MeasuredCell>, crate::layout::fit::PlanError> {
        let mut plans = Vec::new();
        reserve_source(&mut plans, self.empty.len())?;
        for (index, (cell, &rect)) in self.empty.iter().zip(rects).enumerate() {
            crate::operation::check()?;
            let local = TextRequestContext::new(cell.theme(self), theme.text);
            let address = self.empty_address(index)?;
            let strips = rendering::plan_facet_strip(
                destination.source.expect("partitioned plot"),
                &cell.label,
                &address,
                rect,
                &local,
            )?;
            let path = self.owner.clone().facet(cell.key.try_copy()?);
            let annotations = destination.measure(
                &cell.notes,
                &cell.key,
                &path,
                rect,
                &local,
                &crate::layout::fit::FitScope::new(&address, 0),
            )?;
            plans.push(MeasuredCell {
                slot: cell.slot,
                path,
                rect,
                surface: local.surfaces.plot_panel,
                strips,
                layer: format!("facet-strip-{}", cell.slot.0),
                annotations,
            });
        }
        Ok(plans)
    }
}

impl MeasuredCell {
    pub(crate) fn report(&self, height: f64) -> Result<LayoutNode> {
        let mut node = LayoutNode::new(
            self.path.clone(),
            LayoutRole::Panel,
            Rect::from_panel(self.rect, height)?,
            Some(RectRef::panel(self.path.clone())),
        );
        reserve_source(&mut node.children, self.strips.len())?;
        for (index, strip) in self.strips.iter().enumerate() {
            node.children.push(LayoutNode::text_decoration(
                &self.path,
                LayoutRole::FacetStrip,
                index,
                strip.bounds,
                strip.text.placement,
                &strip.text.plan,
                height,
            )?);
        }
        Ok(node)
    }
}
