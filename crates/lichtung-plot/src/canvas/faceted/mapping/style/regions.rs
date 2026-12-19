//! Independent regional declarations on a projected Matrix or Marginal.
//! Match effective Matrix cells through the receiver's rule selection.
use super::{
    grammar, invalid, plot, table, Arc, InlineTable, Item, PlotStyle, Result, Schema, Value,
};
use crate::{builder::PlotDescription, data::PanelDraw, plots::MatrixMark};

type Requests = Vec<(String, Arc<Item>)>;
const NAMES: [&str; 7] = [
    "joint",
    "top",
    "right",
    "diagonal",
    "off_diagonal",
    "lower",
    "upper",
];

pub(super) fn schema(ctx: &mut Schema) -> serde_json::Value {
    let child = plot::schema(ctx, false);
    grammar::with(
        grammar::object(NAMES.map(|name| (name, child.clone())), &[]),
        serde_json::json!({"minProperties":1}),
    )
}

pub(super) fn project(item: &Item) -> Result<Value> {
    let mut styles = InlineTable::new();
    for (name, region) in table(item)?.iter() {
        let plot = super::required(table(region)?, "plot")?;
        styles.insert(name, plot::project(plot, None, false)?);
    }
    Ok(styles.into())
}

pub(super) fn read(item: Option<&Item>, host: &Item) -> Result<Requests> {
    let mut result = Vec::new();
    let Some(item) = item else { return Ok(result) };
    let names = match host.get("kind").and_then(Item::as_str) {
        Some("marginal") => &NAMES[..3],
        Some("matrix") => &NAMES[3..],
        _ => return Err(invalid("region_plots requires Matrix or Marginal")),
    };
    for (name, style) in table(item)?.iter() {
        if !names.contains(&name) {
            return Err(invalid(format!("invalid region_plots.{name}")));
        }
        PlotStyle::read(style, name, false)?;
        result.push((name.to_owned(), Arc::new(style.clone())));
    }
    if result.is_empty() {
        return Err(invalid("empty region_plots style"));
    }
    Ok(result)
}

pub(super) fn apply(host: &mut PlotDescription, draw: &PanelDraw) -> Result<()> {
    let Some(recipe) = draw.panel_recipe() else {
        return Ok(());
    };
    for (name, styled) in &recipe.region_plots {
        let appearance = Item::Value(
            styled
                .get_plot()
                .expect("independent region")
                .description()
                .capture_style(false)?,
        );
        let apply =
            |child: &mut PlotDescription| PlotStyle::read(&appearance, name, false)?.apply(child);
        if let Some(panel) = host
            .payload_mut()
            .strips
            .iter_mut()
            .flatten()
            .find(|p| p.binding.strip.field() == name)
        {
            panel.binding.draw = styled.clone();
            apply(&mut panel.child)?;
            continue;
        }
        let grid = host
            .matrix_variables()
            .ok_or_else(|| invalid(format!("missing regional draw {name}")))?;
        let regions = host
            .payload
            .matrix_regions
            .as_ref()
            .ok_or_else(|| invalid("missing Matrix regions"))?;
        let Some(MatrixMark::Draw(rule)) = regions
            .rules
            .regional()
            .into_iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, m)| m.as_ref())
        else {
            return Err(invalid(format!("missing Matrix rule {name}")));
        };
        let mut selected = Vec::new();
        for (row, &y) in grid.rows().iter().enumerate() {
            for x in 0..grid.row_width(row) {
                crate::operation::check()?;
                if regions
                    .rules
                    .panel_draw(grid, row, x)
                    .is_some_and(|d| std::ptr::eq(d, rule))
                {
                    selected.push((y, x));
                }
            }
        }
        let regions = host
            .payload_mut()
            .matrix_regions
            .as_mut()
            .expect("checked Matrix");
        let slot = match name.as_str() {
            "diagonal" => &mut regions.rules.diagonal,
            "off_diagonal" => &mut regions.rules.off_diagonal,
            "lower" => &mut regions.rules.lower,
            "upper" => &mut regions.rules.upper,
            _ => return Err(invalid("invalid Matrix role")),
        };
        *slot = Some(MatrixMark::Draw(styled.clone()));
        for cell in selected {
            apply(
                &mut regions
                    .cells
                    .get_mut(&cell)
                    .ok_or_else(|| invalid("missing Matrix cell"))?
                    .child,
            )?;
        }
    }
    Ok(())
}
