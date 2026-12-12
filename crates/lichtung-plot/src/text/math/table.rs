//! Common column model. Absence of a cell differs from an authored empty
//! cell; the former contributes no new width or baseline requirement.

use super::{copy, push, Align, Environment, Formula, Grid, Id, Result, Span};

pub(super) struct Table {
    pub(super) name: String,
    pub(super) grid: Grid,
    pub(super) row: Vec<Id>,
    limit: Option<usize>,
}

impl Table {
    pub(super) fn new(formula: &Formula, span: Span, name: &str, spec: &str) -> Result<Self> {
        use Align::{Center, Left, Right};
        use Environment::{
            Aligned, AlignedAt, Array, Cases, Display, Gathered, Matrix, SmallMatrix, Split,
            Substack,
        };
        let (environment, left, right) = match name {
            "matrix" => (Matrix, None, None),
            "pmatrix" => (Matrix, Some('('), Some(')')),
            "bmatrix" => (Matrix, Some('['), Some(']')),
            "Bmatrix" => (Matrix, Some('{'), Some('}')),
            "vmatrix" => (Matrix, Some('|'), Some('|')),
            "Vmatrix" => (Matrix, Some('‖'), Some('‖')),
            "smallmatrix" => (SmallMatrix, None, None),
            "array" => (Array, None, None),
            "cases" => (Cases, Some('{'), None),
            "aligned" | "align*" => (Aligned, None, None),
            "alignedat" | "alignat*" => (AlignedAt, None, None),
            "gathered" | "gather*" => (Gathered, None, None),
            "split" => (Split, None, None),
            "equation*" | "displaymath" | "" => (Display, None, None),
            "substack" => (Substack, None, None),
            _ => return Err(formula.error(span, format!("unknown math environment {name}"))),
        };
        let mut rules = Vec::new();
        let mut align = Vec::new();
        let limit = match environment {
            Array => {
                for c in spec.chars().filter(|c| !c.is_whitespace()) {
                    match c {
                        'l' => push(&mut align, Left)?,
                        'c' => push(&mut align, Center)?,
                        'r' => push(&mut align, Right)?,
                        '|' => push(&mut rules, align.len())?,
                        _ => {
                            return Err(
                                formula.error(span, "expected l, c, r or | in array columns")
                            )
                        }
                    }
                }
                if align.is_empty() {
                    return Err(formula.error(span, "array requires at least one column"));
                }
                Some(align.len())
            }
            Aligned | AlignedAt | Split => {
                align = vec![Right, Left];
                match environment {
                    Split => Some(2),
                    AlignedAt => {
                        let count = spec
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|n| n.checked_mul(2))
                            .filter(|n| *n != 0 && *n <= isize::MAX as usize / size_of::<Id>())
                            .ok_or_else(|| {
                                formula.error(
                                    span,
                                    "expected a positive representable number of alignment pairs",
                                )
                            })?;
                        Some(count)
                    }
                    _ => None,
                }
            }
            Cases => {
                align = vec![Left, Left];
                Some(2)
            }
            _ => {
                align = vec![Center];
                (!matches!(environment, Matrix | SmallMatrix)).then_some(1)
            }
        };
        Ok(Self {
            name: copy(name)?,
            grid: Grid {
                environment,
                left,
                right,
                columns: limit.unwrap_or_default(),
                align,
                rules,
                rows: Vec::new(),
            },
            row: Vec::new(),
            limit,
        })
    }

    pub(super) fn cell(
        &mut self,
        formula: &Formula,
        cell: Id,
        separator: Option<Span>,
    ) -> Result<()> {
        push(&mut self.row, cell)?;
        if let Some(span) = separator {
            if self.limit == Some(self.row.len()) {
                return Err(formula.error(
                    span,
                    format!(
                        "excess alignment tab in row {}, column {}",
                        self.grid.rows.len() + 1,
                        self.row.len() + 1
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn finish_row(&mut self) -> Result<()> {
        self.grid.columns = self.grid.columns.max(self.row.len());
        push(&mut self.grid.rows, std::mem::take(&mut self.row))
    }
}
