//! Member-changing edits rebind only the effective Matrix drawings.
use super::Plot;
use crate::{
    data::{PanelDraw, RawKey, SourceRows},
    kind::{MappedMatrix, Matrix, MatrixFamily},
    layout::PanelPath,
    plots::{
        matrix::regions::{Regions, Rules},
        MatrixMark,
    },
    CategoryValues, Error, Result,
};
use std::marker::PhantomData;

impl<K: MatrixFamily> Plot<K> {
    fn map_matrix(
        mut self,
        members_changed: bool,
        edit: impl FnOnce(&mut Rules),
    ) -> Result<Plot<MappedMatrix>> {
        let mut rules = self
            .description
            .payload
            .matrix_regions
            .as_ref()
            .map(|r| r.rules.clone())
            .unwrap_or_default();
        edit(&mut rules);
        let regions = Regions::bind(&self.description, rules, members_changed)?;
        self.description.payload_mut().matrix_regions = Some(Box::new(regions));
        Ok(Plot {
            description: self.description,
            marker: PhantomData,
        })
    }

    /// Replace the univariate drawing at occupied equal-key pairs.
    pub fn diagonal(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.map_matrix(false, |rules| rules.diagonal = Some(mark.into()))
    }

    /// Replace the default bivariate drawing, including unequal keys at equal positions.
    pub fn off_diagonal(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.map_matrix(false, |rules| rules.off_diagonal = Some(mark.into()))
    }

    /// Replace unequal-key pairs strictly below the positional diagonal.
    pub fn lower(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.map_matrix(false, |rules| rules.lower = Some(mark.into()))
    }

    /// Replace unequal-key pairs strictly above the positional diagonal.
    pub fn upper(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.map_matrix(false, |rules| rules.upper = Some(mark.into()))
    }

    /// Replace one occupied cell by original keys, ahead of every regional rule.
    pub fn pair_mark(
        self,
        x: impl Into<RawKey>,
        y: impl Into<RawKey>,
        mark: impl Into<MatrixMark>,
    ) -> Result<Plot<MappedMatrix>> {
        let keys = [x.into(), y.into()];
        self.map_matrix(false, |rules| {
            rules.pairs.retain(|(pair, _)| pair != &keys);
            rules.pairs.push((keys, mark.into()));
        })
    }
}

impl Plot<MappedMatrix> {
    /// Resume the effective regional rule at an occupied pair.
    pub fn clear_pair_mark(self, x: impl Into<RawKey>, y: impl Into<RawKey>) -> Result<Self> {
        let keys = [x.into(), y.into()];
        self.description
            .matrix_variables()
            .expect("Matrix")
            .cell(&keys[0], &keys[1])?;
        self.map_matrix(false, |rules| rules.pairs.retain(|(pair, _)| pair != &keys))
    }

    /// Effective original draw before local edits. Native and blank cells
    /// have no draw. Missing or corner-masked cells are errors.
    pub fn panel_draw(&self, panel: &PanelPath) -> Result<Option<&PanelDraw>> {
        let [crate::layout::PanelStep::Matrix(x, y)] = panel.steps() else {
            return Err(Error::Data(
                format!("expected a Matrix cell at {panel:?}").into(),
            ));
        };
        let grid = self.description.matrix_variables().expect("Matrix");
        let (x, y) = grid.cell(x, y)?;
        let row = grid.row_position(y).expect("occupied row");
        let regions = self
            .description
            .payload
            .matrix_regions
            .as_ref()
            .expect("mapped Matrix");
        Ok(regions.rules.panel_draw(grid, row, x))
    }

    /// Snapshot the bound child at a Matrix path.
    pub fn get_panel(&self, panel: &PanelPath) -> Result<Plot> {
        let cell = self
            .description
            .matrix_child(panel)?
            .ok_or_else(|| Error::Data(format!("no mounted Matrix child at {panel:?}").into()))?;
        Ok(Plot {
            description: cell.child.clone(),
            marker: PhantomData,
        })
    }

    fn edit_members(
        self,
        changed: bool,
        edit: impl FnOnce(Plot<Matrix>) -> Plot<Matrix>,
    ) -> Result<Self> {
        edit(Plot {
            description: self.description,
            marker: PhantomData,
        })
        .map_matrix(changed, |_| {})
    }

    /// Change occupancy by position, binding only newly occupied children.
    pub fn corner(self, corner: bool) -> Result<Self> {
        self.edit_members(false, |plot| plot.corner(corner))
    }

    /// Rebuild projected drawings with the given parent observation IDs.
    pub fn source_rows(self, rows: SourceRows) -> Result<Self> {
        if self.description.source_row_map().is_some_and(|old| {
            old == &rows && old.vector_source().same_binding(rows.vector_source())
        }) {
            return Ok(self);
        }
        self.edit_members(true, |plot| plot.source_rows(rows))
    }

    /// Rebuild projected drawings with a new categorical color channel.
    pub fn hue(self, values: CategoryValues) -> Result<Self> {
        if self.description.payload.hue.as_ref().is_some_and(|old| {
            old == &values && old.vector_source().same_binding(values.vector_source())
        }) {
            return Ok(self);
        }
        self.edit_members(true, |plot| plot.hue(values))
    }

    /// Rebuild projected drawings with a new graphical grouping channel.
    pub fn group(self, values: CategoryValues) -> Result<Self> {
        if self.description.payload.group.as_ref().is_some_and(|old| {
            old == &values && old.vector_source().same_binding(values.vector_source())
        }) {
            return Ok(self);
        }
        self.edit_members(true, |plot| plot.group(values))
    }
}
