//! Keep guide owners distinct from their current display strings and row inputs.
use std::sync::Arc;

use toml_edit::{InlineTable, Item, TableLike};

use crate::{
    elements::{LayerKey, PointLabels},
    recipe::{
        codec::{invalid, Codec},
        style::{project_text, ProseStyle},
    },
    scales::ColorChannel,
    Result,
};

use super::{super::point_labels, PlotDescription, StyleEdit};

mod attachments;
pub(super) use attachments::schema;

fn capture_key(key: &LayerKey, name: &str, fields: &mut InlineTable) -> Result<()> {
    if let LayerKey::Label(text) = key {
        ProseStyle::insert(fields, name, text)?;
    }
    Ok(())
}

fn project_key(key: Option<&Item>, name: &str, fields: &mut InlineTable) -> Result<()> {
    if let Some(item) = key {
        let key = LayerKey::decode(item, None).map_err(|e| e.with_prefix(name))?;
        capture_key(&key, name, fields)?;
    }
    Ok(())
}

fn apply_key(style: &ProseStyle, key: &mut LayerKey, name: &str) -> Result<()> {
    let LayerKey::Label(text) = key else {
        return Err(invalid(format!(
            "{name}: expected an existing whole-layer label"
        )));
    };
    style.apply(text, name)
}

// Keep the title, the channel which owns it and the recipe field together.
// In particular, fixed geometry or per-row literal paint has no title role.
#[derive(Clone, Copy)]
enum Title {
    Color,
    Hue,
    Size,
    Width,
}

const TITLES: [Title; 4] = [Title::Color, Title::Hue, Title::Size, Title::Width];

impl Title {
    fn name(self) -> &'static str {
        match self {
            Self::Color => "color_label",
            Self::Hue => "raincloud_hue_label",
            Self::Size => "point_size_label",
            Self::Width => "line_width_label",
        }
    }

    fn text(self, plot: &PlotDescription) -> &crate::Text {
        match self {
            Self::Color => &plot.payload.color_label,
            Self::Hue => &plot.payload.raincloud_hue_label,
            Self::Size => &plot.payload.point_size_label,
            Self::Width => &plot.payload.line_width_label,
        }
    }

    fn target(self, plot: &mut PlotDescription) -> Result<&mut crate::Text> {
        let exists = match self {
            Self::Color => {
                plot.color_col().is_some()
                    || matches!(
                        plot.primary_color_spec(),
                        Some(
                            ColorChannel::Numeric { .. }
                                | ColorChannel::Categorical(_)
                                | ColorChannel::Components { .. }
                        )
                    )
            }
            Self::Hue => plot.raincloud_hue_title().is_some(),
            Self::Size => plot.point_size_spec().is_some(),
            Self::Width => plot.line_width_spec().is_some(),
        };
        if !exists || !plot.primary_present_spec() {
            return Err(invalid(format!(
                "{}: missing target guide channel",
                self.name()
            )));
        }
        let p = plot.payload_mut();
        Ok(match self {
            Self::Color => &mut p.color_label,
            Self::Hue => &mut p.raincloud_hue_label,
            Self::Size => &mut p.point_size_label,
            Self::Width => &mut p.line_width_label,
        })
    }
}

fn capture_channels(plot: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    for title in TITLES {
        ProseStyle::insert(fields, title.name(), title.text(plot))?;
    }
    if let Some(labels) = &plot.payload.point_labels {
        point_labels::capture_style(fields, &labels.options)?;
    }
    Ok(())
}

fn project_channels(plot: &Item, fields: &mut InlineTable) -> Result<()> {
    let source = plot
        .as_table_like()
        .ok_or_else(|| invalid("expected a plot"))?;
    project_text(source, fields, &TITLES.map(Title::name))?;
    point_labels::project_style(plot, fields)
}

struct Channels {
    titles: Vec<(Title, ProseStyle)>,
    labels: Option<PointLabels>,
}

impl Channels {
    fn read(fields: &dyn TableLike) -> Result<Self> {
        let mut titles = Vec::new();
        for title in TITLES {
            if fields.contains_key(title.name()) {
                titles.push((title, ProseStyle::read(fields, title.name())?));
            }
        }
        Ok(Self {
            titles,
            labels: point_labels::read_style(fields)?,
        })
    }

    fn apply(self, plot: &mut PlotDescription) -> Result<()> {
        for (title, style) in self.titles {
            style.apply(title.target(plot)?, title.name())?;
        }
        if let Some(style) = self.labels {
            if !plot.primary_present_spec() {
                return Err(invalid("labels_at: missing primary layer"));
            }
            point_labels::apply_style(
                style,
                plot.payload_mut().point_labels.as_mut().map(Arc::make_mut),
                None,
            )?;
        }
        Ok(())
    }
}

pub(super) fn capture(plot: &PlotDescription, fields: &mut InlineTable) -> Result<()> {
    if plot.primary_present_spec() {
        capture_channels(plot, fields)?;
        capture_key(&plot.payload.series_key, "series_key", fields)?;
    }
    attachments::capture(plot, fields)
}

pub(super) fn project(item: &Item, fields: &mut InlineTable) -> Result<()> {
    if item.get("primary_present").and_then(Item::as_bool) != Some(false) {
        project_channels(item, fields)?;
        project_key(item.get("series_key"), "series_key", fields)?;
    }
    attachments::project(item, fields)
}

pub(super) fn read(fields: &dyn TableLike) -> Result<StyleEdit> {
    let channels = Channels::read(fields)?;
    let series = ProseStyle::read(fields, "series_key")?;
    let added = attachments::read(fields)?;
    Ok(Box::new(move |plot| {
        if !series.is_empty() {
            if !plot.primary_present_spec() {
                return Err(invalid("series_key: missing primary layer"));
            }
            apply_key(&series, &mut plot.payload_mut().series_key, "series_key")?;
        }
        channels.apply(plot)?;
        added(plot)
    }))
}
