//! Original-key rules are stored once. Only selected, occupied cells own children.
use crate::{
    builder::{mount::MountedPanel, PlotDescription},
    data::{
        DataRole, IntoPanelDraw, PanelData, PanelDraw, PanelDrawKind, PanelInputs, RawKey,
        VariableValues,
    },
    elements::ViewTarget,
    layout::{PanelPath, PanelStep},
    Error, Plot, Result,
};
use std::collections::{BTreeMap, BTreeSet};

/// A Matrix region accepts any `IntoPanelDraw` directly, or a structural choice.
#[derive(Clone)]
pub enum MatrixMark {
    /// Retain a framed, overlayable measurement pair without a primary mark.
    Blank,
    /// Use the general bivariate rule (scatter by default), even on equal keys.
    Pair,
    /// Equal keys supply Value; distinct keys supply X and Y.
    Draw(PanelDraw),
}
impl<D: IntoPanelDraw> From<D> for MatrixMark {
    fn from(draw: D) -> Self {
        Self::Draw(draw.into_panel_draw())
    }
}

/// Binding-time address of one rule, including currently empty regions.
#[doc(hidden)]
pub enum MatrixRegion {
    Diagonal,
    OffDiagonal,
    Lower,
    Upper,
    Pair([RawKey; 2]),
}

#[derive(Clone, Default)]
pub(crate) struct Rules {
    pub(crate) diagonal: Option<MatrixMark>,
    pub(crate) off_diagonal: Option<MatrixMark>,
    pub(crate) lower: Option<MatrixMark>,
    pub(crate) upper: Option<MatrixMark>,
    pub(crate) pairs: BTreeMap<(usize, usize), ([RawKey; 2], MatrixMark)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input {
    Blank,
    Pair,
    Value,
}
pub(crate) type Cell = MountedPanel<Input>;

#[derive(Clone, Default)]
pub(crate) struct Regions {
    pub(crate) rules: Rules,
    // Catalog slots, not display positions. Y first, then X.
    pub(crate) cells: BTreeMap<(usize, usize), Cell>,
    scatter_diagonal: BTreeSet<usize>,
    points: bool,
}

enum Selection<'a> {
    Kde,
    Scatter,
    Child(Input, Option<&'a PanelDraw>),
}

impl Rules {
    pub(crate) fn draws(&self) -> impl Iterator<Item = &PanelDraw> {
        self.regional()
            .into_iter()
            .filter_map(|(_, mark)| mark.as_ref())
            .chain(self.pairs.values().map(|(_, mark)| mark))
            .filter_map(|mark| match mark {
                MatrixMark::Draw(draw) => Some(draw),
                _ => None,
            })
    }

    fn select(&self, grid: &VariableValues, row: usize, x: usize) -> Selection<'_> {
        let y = grid.rows()[row];
        let explicit = self.pairs.get(&(x, y));
        let region = if x == y {
            self.diagonal.as_ref()
        } else {
            match x.cmp(&row) {
                std::cmp::Ordering::Less => self.lower.as_ref(),
                std::cmp::Ordering::Greater => self.upper.as_ref(),
                std::cmp::Ordering::Equal => None,
            }
            .or(self.off_diagonal.as_ref())
        };
        let mark = explicit.map(|(_, m)| m).or(region);
        let pair = matches!(mark, Some(MatrixMark::Pair));
        let mark = if pair {
            self.off_diagonal.as_ref()
        } else {
            mark
        };
        let single = x == y && !pair;
        match mark {
            Some(MatrixMark::Draw(draw)) => {
                Selection::Child(if single { Input::Value } else { Input::Pair }, Some(draw))
            }
            Some(MatrixMark::Blank) => Selection::Child(Input::Blank, None),
            _ if single => Selection::Kde,
            _ => Selection::Scatter,
        }
    }

    pub(crate) fn panel_draw(
        &self,
        grid: &VariableValues,
        row: usize,
        x: usize,
    ) -> Option<&PanelDraw> {
        match self.select(grid, row, x) {
            Selection::Child(_, draw) => draw,
            Selection::Kde | Selection::Scatter => None,
        }
    }

    pub(crate) fn regional(&self) -> [(&'static str, &Option<MatrixMark>); 4] {
        [
            ("diagonal", &self.diagonal),
            ("off_diagonal", &self.off_diagonal),
            ("lower", &self.lower),
            ("upper", &self.upper),
        ]
    }

    fn draw_path(&self, draw: &PanelDraw, pair_order: &[(usize, usize)]) -> String {
        let owns = |mark: &MatrixMark| matches!(mark, MatrixMark::Draw(d) if std::ptr::eq(d, draw));
        if let Some((name, _)) = self
            .regional()
            .into_iter()
            .find(|(_, mark)| mark.as_ref().is_some_and(owns))
        {
            return format!("{name}.draw");
        }
        let index = if pair_order.is_empty() {
            self.pairs.values().position(|(_, mark)| owns(mark))
        } else {
            pair_order.iter().position(|key| owns(&self.pairs[key].1))
        }
        .expect("selected rule");
        format!("pairs[{index}].draw")
    }
}

fn inputs(
    chart: &PlotDescription,
    x: usize,
    y: usize,
    single: bool,
    field: impl Fn(&crate::data::NamedNumericValues) -> crate::NumericValues,
) -> Result<PanelInputs> {
    let vars = chart.matrix_variables().expect("Matrix").variables();
    let input = |i: usize| field(&vars[i]);
    let mut base = PanelInputs::new();
    if single {
        base = base.numeric(DataRole::Value, input(x))?;
    } else {
        base = base
            .numeric(DataRole::X, input(x))?
            .numeric(DataRole::Y, input(y))?;
    }
    for (role, column) in [
        (DataRole::Hue, &chart.payload.hue),
        (DataRole::Group, &chart.payload.group),
    ] {
        if let Some(column) = column {
            base = base.category(role, column.clone())?;
        }
    }
    if let Some(ids) = &chart.payload.source_rows {
        base = base.source_rows(ids.clone())?;
    }
    Ok(base)
}

impl MatrixRegion {
    // Only establish a constructor's role layout. Never read a masked
    // column to bind an empty region; each actual draw gets its own axes.
    pub(crate) fn inputs(&self, chart: &PlotDescription) -> Result<PanelInputs> {
        let grid = chart.matrix_variables().expect("Matrix");
        grid.validate()?;
        // A rule is captured once and replayed against each actual cell.
        // The exemplar's units must not become observed_unit constraints.
        let template =
            |x, y, single| inputs(chart, x, y, single, |v| v.values.matrix_role_template());
        if let Self::Pair([a, b]) = self {
            let (x, y) = grid.cell(a, b)?;
            return template(x, y, x == y);
        }
        if matches!(self, Self::Diagonal) {
            let i = grid
                .rows()
                .iter()
                .copied()
                .find(|&i| grid.diagonal(i))
                .unwrap_or(0);
            return template(i, i, true);
        }
        let (x, y) = grid
            .rows()
            .iter()
            .enumerate()
            .find_map(|(row, &y)| {
                let start = if matches!(self, Self::Upper) {
                    row + 1
                } else {
                    0
                };
                let end = if matches!(self, Self::Lower) {
                    row.min(grid.row_width(row))
                } else {
                    grid.row_width(row)
                };
                (start..end).find(|&x| x != y).map(|x| (x, y))
            })
            .unwrap_or((0, grid.rows()[0]));
        template(x, y, false)
    }
}

fn project(
    chart: &PlotDescription,
    draw: &PanelDraw,
    input: Input,
    path: &PanelPath,
    x: usize,
    y: usize,
) -> Result<PanelData> {
    let vars = chart.matrix_variables().expect("Matrix").variables();
    let base = inputs(chart, x, y, input == Input::Value, |v| {
        chart
            .matrix_source(v)
            .map_or_else(|| v.values.clone(), |u| v.values.with_default_unit(u))
    })?;
    let fields = draw.bind_inputs(&base)?;
    let slots = crate::data::source::collect_source((0..vars[x].values.len()).map(Ok))?;
    // A single projected column may carry IDs that the complete parent
    // domain does not share. Only the parent's alignment can prove them.
    if chart.payload.panel_rows.is_some() {
        fields.project_on(&base, path.clone(), &slots)
    } else {
        let mut aligned = PanelInputs::observations(slots.len());
        if let Some(ids) = chart.source_row_map() {
            aligned = aligned.source_rows(ids.clone())?;
        }
        fields.project_on(&aligned, path.clone(), &slots)
    }
}

fn mount(
    chart: &PlotDescription,
    draw: Option<&PanelDraw>,
    input: Input,
    path: &PanelPath,
    [x, y]: [usize; 2],
    previous: Option<&Cell>,
    same_recipe: bool,
) -> Result<Cell> {
    let child = match draw {
        None => Plot::drawing()
            .axes([
                crate::coordinates::AxisRef::X,
                crate::coordinates::AxisRef::Y,
            ])?
            .into_description(),
        Some(draw) => draw
            .generate(|| project(chart, draw, input, path, x, y))?
            .into_description(),
    };
    if !child.is_single_scientific_area() {
        return Err(Error::Data(
            "Matrix requires a single scientific child area".into(),
        ));
    }
    let measurement =
        (input == Input::Value).then_some(crate::coordinates::Orientation::Horizontal);
    let mut cell = Cell::acquire(child, input, measurement, previous, same_recipe)?;
    chart.install_region_insets(path, &mut cell.child)?;
    Ok(cell)
}

impl Regions {
    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        for cell in self.cells.into_values() {
            cell.release(pending);
        }
        // Even a currently shadowed declaration may own an independent Plot.
        let Rules {
            diagonal,
            off_diagonal,
            lower,
            upper,
            pairs,
        } = self.rules;
        for mark in [diagonal, off_diagonal, lower, upper]
            .into_iter()
            .flatten()
            .chain(pairs.into_values().map(|(_, mark)| mark))
        {
            if let MatrixMark::Draw(draw) = mark {
                draw.take_recursive_contents(pending);
            }
        }
    }

    fn same_draw(
        &self,
        grid: &VariableValues,
        row: usize,
        x: usize,
        draw: Option<&PanelDraw>,
    ) -> bool {
        let Some(draw) = draw else {
            return true;
        };
        self.rules
            .panel_draw(grid, row, x)
            .is_some_and(|old| old.same_declaration(draw))
    }

    pub(crate) fn bind(
        chart: &PlotDescription,
        rules: Rules,
        members_changed: bool,
        owner: &str,
        pair_order: &[(usize, usize)],
    ) -> Result<Self> {
        let grid = chart.matrix_variables().expect("Matrix");
        grid.validate().map_err(|e| e.with_prefix(owner))?;
        chart
            .validate_value_alignment()
            .map_err(|e| e.with_prefix(owner))?;
        for (i, ([x, y], _)) in rules.pairs.values().enumerate() {
            grid.cell(x, y)
                .map_err(|e| e.with_prefix(&format!("{owner}.pairs[{i}]")))?;
        }
        let previous = chart.payload.matrix_regions.as_deref();
        let mut regions = Self {
            rules,
            ..Self::default()
        };
        for (row, &y) in grid.rows().iter().enumerate() {
            for x in 0..grid.row_width(row) {
                crate::operation::check()?;
                let choice = regions.rules.select(grid, row, x);
                let old = previous.and_then(|p| p.cells.get(&(y, x)));
                let (input, draw) = match choice {
                    Selection::Kde => continue,
                    Selection::Scatter => {
                        regions.points = true;
                        if x == y {
                            regions.scatter_diagonal.insert(x);
                        }
                        continue;
                    }
                    Selection::Child(input, draw) => (input, draw),
                };
                let mut same_recipe = false;
                if let (Some(previous), Some(cell)) = (previous, old) {
                    let same = cell.binding == input && previous.same_draw(grid, row, x, draw);
                    if same
                        && (!members_changed
                            || draw.is_none_or(|d| d.kind() == PanelDrawKind::Plot))
                    {
                        regions.cells.insert((y, x), cell.clone());
                        continue;
                    }
                    same_recipe = same && draw.is_some_and(|d| d.kind() == PanelDrawKind::Recipe);
                }
                let [a, b] = [x, y].map(|i| grid.variables()[i].key.clone());
                let path = PanelPath::root().matrix(a, b);
                let cell =
                    mount(chart, draw, input, &path, [x, y], old, same_recipe).map_err(|e| {
                        let rule = draw.map_or_else(
                            || "blank".to_owned(),
                            |d| regions.rules.draw_path(d, pair_order),
                        );
                        let mut error = e.with_prefix(&format!("{owner}.{rule} at {path:?}"));
                        if let Error::Data(d) = &mut error {
                            *d = d.clone().with_context(d.context().clone().with_panel(path));
                        }
                        error
                    })?;
                regions.cells.insert((y, x), cell);
            }
        }
        Ok(regions)
    }
}

impl PlotDescription {
    pub(crate) fn matrix_density(&self, column: usize) -> bool {
        self.matrix_variables().expect("Matrix").diagonal(column)
            && self.payload.matrix_regions.as_ref().is_none_or(|r| {
                !r.cells.contains_key(&(column, column)) && !r.scatter_diagonal.contains(&column)
            })
    }

    pub(crate) fn matrix_has_points(&self) -> bool {
        self.payload.matrix_regions.as_ref().map_or_else(
            || self.matrix_variables().expect("Matrix").has_points(),
            |r| r.points,
        )
    }

    pub(crate) fn matrix_has_density(&self) -> bool {
        let grid = self.matrix_variables().expect("Matrix");
        if self.payload.matrix_regions.is_none() {
            return grid.has_density();
        }
        grid.rows().iter().any(|&i| self.matrix_density(i))
    }

    pub(crate) fn matrix_child(&self, panel: &PanelPath) -> Result<Option<&Cell>> {
        let [PanelStep::Matrix(x, y)] = panel.steps() else {
            return Ok(None);
        };
        let Some(grid) = self.matrix_variables() else {
            return Ok(None);
        };
        let (x, y) = grid.cell(x, y)?;
        Ok(self
            .payload
            .matrix_regions
            .as_ref()
            .and_then(|r| r.cells.get(&(y, x))))
    }

    pub(crate) fn edit_matrix_children(
        &mut self,
        target: Option<&ViewTarget>,
        mut edit: impl FnMut(&mut Cell) -> Result<()>,
    ) -> Result<bool> {
        let Some(ViewTarget::Members(paths)) = target else {
            return Ok(false);
        };
        let Some(grid) = self.matrix_variables() else {
            return Ok(false);
        };
        let mut keys = BTreeSet::new();
        let mut other = false;
        for path in paths {
            let [PanelStep::Matrix(x, y)] = path.steps() else {
                other = true;
                continue;
            };
            let (x, y) = grid.cell(x, y)?;
            keys.insert((y, x));
        }
        let Some(regions) = self.payload.matrix_regions.as_ref() else {
            return Ok(false);
        };
        if !keys.iter().any(|k| regions.cells.contains_key(k)) {
            return Ok(false);
        }
        if other || keys.iter().any(|k| !regions.cells.contains_key(k)) {
            return Err(Error::Data(
                "select mounted Matrix children separately from native cells".into(),
            ));
        }
        let regions = self.payload_mut().matrix_regions.as_mut().expect("mapped");
        for key in keys {
            edit(regions.cells.get_mut(&key).expect("validated Matrix child"))?;
        }
        Ok(true)
    }
}
