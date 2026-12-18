//! Member-changing edits rebind only the effective Matrix drawings.
use super::Plot;
use crate::{
    data::{InstanceId, PanelDraw, PanelInputs, RawKey, SourceRows},
    kind::{MappedMatrix, Matrix, MatrixFamily},
    layout::PanelPath,
    plots::{
        matrix::regions::{Regions, Rules},
        MatrixMark, MatrixRegion,
    },
    CategoryValues, Error, Result,
};
use std::marker::PhantomData;

impl<K: MatrixFamily> Plot<K> {
    fn map_matrix(
        mut self,
        members_changed: bool,
        edit: impl FnOnce(&mut Rules, &crate::data::VariableValues) -> Result<()>,
    ) -> Result<Plot<MappedMatrix>> {
        self.description.validate_mapping()?;
        let mut rules = self
            .description
            .payload
            .matrix_regions
            .as_ref()
            .map(|r| r.rules.clone())
            .unwrap_or_default();
        edit(
            &mut rules,
            self.description.matrix_variables().expect("Matrix"),
        )?;
        self.description.validate_region_insets()?;
        let regions = Regions::bind(&self.description, rules, members_changed, "matrix", &[])?;
        self.description.payload_mut().matrix_regions = Some(Box::new(regions));
        self.description.retire_native_insets()?;
        Ok(Plot {
            description: self.description,
            marker: PhantomData,
        })
    }

    /// Capture full-length roles for one regional constructor.
    #[doc(hidden)]
    pub fn matrix_inputs(&self, region: &MatrixRegion) -> Result<PanelInputs> {
        region.inputs(&self.description)
    }

    /// Resolve a set of declarations before acquiring any child.
    #[doc(hidden)]
    pub fn matrix_marks(
        self,
        marks: impl IntoIterator<Item = (MatrixRegion, MatrixMark)>,
    ) -> Result<Plot<MappedMatrix>> {
        self.map_matrix(false, |rules, grid| {
            for (region, mark) in marks {
                match region {
                    MatrixRegion::Diagonal => rules.diagonal = Some(mark),
                    MatrixRegion::OffDiagonal => rules.off_diagonal = Some(mark),
                    MatrixRegion::Lower => rules.lower = Some(mark),
                    MatrixRegion::Upper => rules.upper = Some(mark),
                    MatrixRegion::Pair(keys) => {
                        let cell = grid.cell(&keys[0], &keys[1])?;
                        rules.pairs.insert(cell, (keys, mark));
                    }
                }
            }
            Ok(())
        })
    }

    /// Replace the univariate drawing at occupied equal-key pairs.
    pub fn diagonal(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.matrix_marks([(MatrixRegion::Diagonal, mark.into())])
    }

    /// Replace the default bivariate drawing, including unequal keys at equal positions.
    pub fn off_diagonal(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.matrix_marks([(MatrixRegion::OffDiagonal, mark.into())])
    }

    /// Replace unequal-key pairs strictly below the positional diagonal.
    pub fn lower(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.matrix_marks([(MatrixRegion::Lower, mark.into())])
    }

    /// Replace unequal-key pairs strictly above the positional diagonal.
    pub fn upper(self, mark: impl Into<MatrixMark>) -> Result<Plot<MappedMatrix>> {
        self.matrix_marks([(MatrixRegion::Upper, mark.into())])
    }

    /// Replace one occupied cell by original keys, ahead of every regional rule.
    pub fn pair_mark(
        self,
        x: impl Into<RawKey>,
        y: impl Into<RawKey>,
        mark: impl Into<MatrixMark>,
    ) -> Result<Plot<MappedMatrix>> {
        self.matrix_marks([(MatrixRegion::Pair([x.into(), y.into()]), mark.into())])
    }
}

impl Plot<MappedMatrix> {
    fn regions(&self) -> &Regions {
        self.description
            .payload
            .matrix_regions
            .as_deref()
            .expect("mapped Matrix")
    }

    /// All declared draws, including shadowed rules and empty regions.
    #[doc(hidden)]
    pub fn matrix_draws(&self) -> impl Iterator<Item = &PanelDraw> {
        self.regions().rules.draws()
    }

    /// Actual mounts, birth identities, selected declarations and whether
    /// acquisition exchanged the axes of each declaration.
    #[doc(hidden)]
    pub fn matrix_occurrences(
        &self,
    ) -> impl Iterator<Item = (PanelPath, &InstanceId, Option<&PanelDraw>, bool)> {
        let grid = self.description.matrix_variables().expect("Matrix");
        let regions = self.regions();
        regions.cells.iter().map(move |(&(y, x), cell)| {
            let [a, b] = [x, y].map(|i| grid.variables()[i].key.clone());
            let row = grid.row_position(y).expect("occupied row");
            (
                PanelPath::root().matrix(a, b),
                &cell.identity,
                regions.rules.panel_draw(grid, row, x),
                cell.axes_swapped,
            )
        })
    }

    /// Resume the effective regional rule at an occupied pair.
    pub fn clear_pair_mark(self, x: impl Into<RawKey>, y: impl Into<RawKey>) -> Result<Self> {
        let keys = [x.into(), y.into()];
        self.map_matrix(false, |rules, grid| {
            rules.pairs.remove(&grid.cell(&keys[0], &keys[1])?);
            Ok(())
        })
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
        Ok(self.regions().rules.panel_draw(grid, row, x))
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
        .map_matrix(changed, |_, _| Ok(()))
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
