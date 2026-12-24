//! Interval bands connect each level within its own actual scientific group.
use super::{
    apply_authored_record, group_indices, AuthoredLayer, AuthoredLayerScaleContext, Element,
    ResolvedTheme,
};
use crate::{
    data::{
        source::{collect_source, sort_source_by},
        RawKey,
    },
    elements::{
        drawn_store::ScatterPointMeta, ops::authored_row_group_key, ElementSelection, MemberKey,
    },
    Error, Result,
};
use std::borrow::Cow;

pub(super) struct Track {
    pub(super) rows: Vec<usize>,
    level: Option<f64>,
}

pub(super) fn tracks(
    n: usize,
    layer: Option<&AuthoredLayer>,
    mask: Option<&[bool]>,
) -> Result<Vec<Track>> {
    let levels = layer
        .and_then(|l| l.mapped_result.as_ref())
        .and_then(crate::stats::results::MappedDomain::interval_levels);
    let Some(levels) = levels else {
        return collect_source(
            group_indices(n, layer, mask)?
                .into_iter()
                .map(|rows| Ok(Track { rows, level: None })),
        );
    };
    // The invocation already fixes the group and hue. Use the actual probability
    // as the remaining key; declaration order does not imply draw order.
    if levels.len() != n {
        return Err(Error::Render(
            "interval levels do not align with the band".into(),
        ));
    }
    let grouped = super::grouped_indices(n, mask, |i| levels.get(i).flatten().map(f64::to_bits))?;
    let mut tracks = collect_source(grouped.into_iter().map(|(rows, level)| {
        let level =
            level.ok_or_else(|| Error::Render("missing level in an interval track".into()))?;
        Ok(Track {
            rows,
            level: Some(f64::from_bits(level)),
        })
    }))?;
    sort_source_by(&mut tracks, |a, b| {
        b.level.unwrap().total_cmp(&a.level.unwrap())
    })?;
    Ok(tracks)
}

impl Track {
    pub(super) fn identity(
        &self,
        layer: Option<&AuthoredLayer>,
        first: usize,
    ) -> Result<Option<ScatterPointMeta>> {
        let group = layer.and_then(|l| authored_row_group_key(l, first));
        let Some(p) = self.level else {
            return Ok(group.map(ScatterPointMeta::group));
        };
        let mut key = MemberKey::level(RawKey::Float(p))?;
        if let Some(g) = &group {
            key = key.group(g.clone());
        }
        Ok(Some(
            ScatterPointMeta::default()
                .with_group(group)
                .with_member(Some(key)),
        ))
    }
}

pub(super) fn edited<'a>(
    el: &'a Element,
    layer: Option<&AuthoredLayer>,
    ctx: Option<&AuthoredLayerScaleContext<'_>>,
    meta: Option<&ScatterPointMeta>,
    theme: &ResolvedTheme,
    color: crate::Color,
) -> (
    Cow<'a, Element>,
    Option<crate::elements::model::LocalEditRecord>,
) {
    use crate::elements::model::OverrideKey;
    let (Some(layer), Some(ctx), Some(meta)) = (layer, ctx, meta) else {
        return (Cow::Borrowed(el), None);
    };
    let members = &ctx.lines.members;
    if members.member_overrides.is_empty() {
        return (Cow::Borrowed(el), None);
    }
    let mut result = Cow::Borrowed(el);
    let mut merged_record: Option<crate::elements::model::LocalEditRecord> = None;
    for selection in [
        meta.group_key.clone().map(ElementSelection::Group),
        meta.member_key.clone().map(ElementSelection::Member),
    ]
    .into_iter()
    .flatten()
    {
        for instance in [&layer.id, &el.id] {
            for occurrence in std::iter::once(None).chain(members.occurrence.as_ref().map(Some)) {
                let key = OverrideKey {
                    instance: instance.clone(),
                    occurrence: occurrence.cloned(),
                    selection: Some(selection.clone()),
                };
                if let Some(record) = members.member_overrides.get(&key) {
                    let styled = result.to_mut();
                    if matches!(styled.fill, crate::style::StyleOverride::Inherited) {
                        styled.fill =
                            crate::style::StyleOverride::Set(crate::style::Paint::Solid(color));
                    }
                    apply_authored_record(styled, record, theme);
                    super::paint_mapping::remove_overridden_mappings(styled, record);
                    merged_record
                        .get_or_insert_with(Default::default)
                        .merge_from(record);
                }
            }
        }
    }
    (result, merged_record)
}
