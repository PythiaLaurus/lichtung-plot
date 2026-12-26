//! `lichtung-plot::plots::upset` — UpSet set-intersection plot.
//!
//! Renders mutually exclusive or inclusive set intersections as a coordinated
//! native multi-region figure:
//! - Upper-right: intersection size bars (`ElementRole::Bar`, `ElementSide::Upper`)
//! - Lower-left: marginal set size bars (`ElementRole::Bar`, `ElementSide::Left`)
//! - Lower-right: membership dot matrix (`ElementRole::Point`) with vertical
//!   connectors (`ElementRole::Connector`) joining active sets in each column
//! - Optional mounted attribute sub-panels (`PanelPath::upset_attribute(i)`)
//!   aligned column-for-column above the intersection bars.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names
)]

use std::sync::Arc;

use num_bigint::BigInt;
use num_traits::{Signed, Zero};

use crate::builder::PlotDescription;
use crate::data::{
    set_membership::{
        bigint_ratio_to_f64, bigint_to_exact, format_raw_key, EvaluatedSetMembership,
        IntersectionMode, IntersectionSort, SetMembershipKind, SetMissingPolicy, SetQuantity,
        SetThreshold,
    },
    GroupKey, RawKey, SourceMembers, SourceRows,
};
use crate::elements::{
    model::{ElementRole, ElementSide, MemberKey},
    primary_emit::{with_mark_tag, PrimaryMarkTag},
    ElementRef,
};
use crate::input::PlotInput;
use crate::layout::fit::{FitKind, PlanError};
use crate::layout::{Layout, PhysicalTextAlignment, PixelRect, Projection};
use crate::render::backend::{
    Backend, FillStyle, LineStyle, PlacedText, Point2D, PointStyle, TextAnchor,
};
use crate::render::geometry::GeometrySnapshot;
use crate::spec::{PlotMeasureContext, PlotRenderResult};
use crate::style::{LinePattern, PointShape};
use crate::text::{TextAppearance, TextDirection, TextRequestContext};
use crate::theme::{color_from_rgb, AccentColors};
use crate::{Color, Error, Result};

pub(crate) mod mount;
pub(crate) mod result;
pub use result::UpsetResult;

/// UpSet scientific configuration stored on `PlotInput::Upset`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct UpsetSpec {
    pub(crate) intersection_mode: IntersectionMode,
    pub(crate) sort_by: IntersectionSort,
    pub(crate) min_intersection: Option<SetThreshold>,
    pub(crate) max_intersections: Option<usize>,
    pub(crate) include_outside: bool,
    pub(crate) include_empty_subsets: bool,
    pub(crate) missing: SetMissingPolicy,
}

/// Prepared UpSet semantics computed once during root registration and reused
/// by both layout/rendering and `render_with_results()`.
#[derive(Debug)]
pub(crate) struct PreparedUpset {
    pub(crate) evaluated: EvaluatedSetMembership,
    pub(crate) set_keys: Vec<RawKey>,
    pub(crate) set_labels: Vec<String>,
    pub(crate) displayed_indices: Vec<usize>,
    pub(crate) tick_census: Vec<String>,
    pub(crate) result: UpsetResult,
}

impl PreparedUpset {
    pub(crate) fn scientific_result(&self) -> UpsetResult {
        self.result.clone()
    }

    /// Axis titles and labels that must be admitted to the font census before sealing.
    pub(crate) fn font_census_labels(&self) -> (Vec<String>, [String; 2]) {
        let mut ticks = self.set_labels.clone();
        ticks.extend(self.tick_census.iter().cloned());
        ticks.push("0123456789.-+eE()".to_owned());
        (ticks, self.axis_titles())
    }

    fn axis_titles(&self) -> [String; 2] {
        let set_axis_title = match (
            self.evaluated.algebra.is_mass,
            &self.evaluated.algebra.mass_unit,
        ) {
            (false, _) => "Set count".to_owned(),
            (true, Some(u)) => format!("Set mass ({})", u.expression()),
            (true, None) => "Set mass".to_owned(),
        };
        let inter_axis_title = match (
            self.evaluated.intersection_mode,
            self.evaluated.algebra.is_mass,
            &self.evaluated.algebra.mass_unit,
        ) {
            (IntersectionMode::Exclusive, false, _) => "Intersection count".to_owned(),
            (IntersectionMode::Inclusive, false, _) => "Inclusive intersection count".to_owned(),
            (IntersectionMode::Exclusive, true, Some(u)) => {
                format!("Intersection mass ({})", u.expression())
            }
            (IntersectionMode::Exclusive, true, None) => "Intersection mass".to_owned(),
            (IntersectionMode::Inclusive, true, Some(u)) => {
                format!("Inclusive intersection mass ({})", u.expression())
            }
            (IntersectionMode::Inclusive, true, None) => "Inclusive intersection mass".to_owned(),
        };
        [set_axis_title, inter_axis_title]
    }
}

pub(crate) fn prepare(chart: &PlotDescription, owner: &ElementRef) -> Result<PreparedUpset> {
    let PlotInput::Upset {
        membership,
        weights,
        spec,
    } = chart.payload.input.as_ref()
    else {
        return Err(Error::Render("expected UpSet input".into()));
    };

    // Validate source_rows alignment against the actual input domain.
    if let Some(sr) = &chart.payload.source_rows {
        match membership.kind() {
            SetMembershipKind::Indicators => {
                let n = membership.observation_count().unwrap_or(0);
                if sr.len() != n {
                    return Err(Error::Data(
                        format!(
                            "upset: source_rows length {} does not match {n} indicator observations",
                            sr.len()
                        )
                        .into(),
                    ));
                }
            }
            SetMembershipKind::Counts | SetMembershipKind::Mass => {
                let m = membership.entry_count().unwrap_or(0);
                if sr.len() != m {
                    return Err(Error::Data(
                        format!(
                            "upset: source_rows length {} does not match {m} supplied intersection entries",
                            sr.len()
                        )
                        .into(),
                    ));
                }
            }
        }
    }

    let evaluated = membership.evaluate(
        weights.as_ref(),
        spec.missing,
        spec.intersection_mode,
        spec.sort_by,
        spec.min_intersection.as_ref(),
        spec.max_intersections,
        spec.include_outside,
        spec.include_empty_subsets,
    )?;

    let set_keys: Vec<RawKey> = membership
        .set_keys()
        .iter()
        .map(|k| k.expect("validated set key").clone())
        .collect();
    let set_labels: Vec<String> = set_keys.iter().map(format_raw_key).collect();
    let displayed_indices: Vec<usize> = evaluated
        .intersections
        .iter()
        .enumerate()
        .filter_map(|(i, item)| item.displayed.then_some(i))
        .collect();

    let (max_inter_qty, max_set_qty) = max_quantities(&evaluated, &displayed_indices);
    let mut tick_census = Vec::new();
    for steps in 1..=4 {
        for tick in compute_quantity_ticks(&max_inter_qty, steps)? {
            tick_census.push(tick.label);
        }
    }
    for steps in 1..=3 {
        for tick in compute_quantity_ticks(&max_set_qty, steps)? {
            tick_census.push(tick.label);
        }
    }

    let result = UpsetResult::build(chart, owner, membership, &evaluated)?;

    Ok(PreparedUpset {
        evaluated,
        set_keys,
        set_labels,
        displayed_indices,
        tick_census,
        result,
    })
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &TextRequestContext<'_, '_>,
) -> (f64, f64) {
    let (k, d) = if let Some(crate::orchestrator::registration::FamilyRef::Upset(prep)) =
        registered.map(|r| r.family.as_ref())
    {
        (prep.set_keys.len(), prep.displayed_indices.len())
    } else if let PlotInput::Upset { membership, .. } = chart.payload.input.as_ref() {
        (membership.set_count(), 1)
    } else {
        (1, 1)
    };
    let n_attr = chart.payload.upset_attributes.len();
    let tick_size = theme
        .typography
        .get_axes()
        .get_tick_label()
        .get_font_size()
        .max(8.0);
    let min_col = (d.max(1) as f64) * 14.0;
    let min_width = 110.0 + min_col.min(420.0);
    let min_matrix_h = ((k.max(1) as f64) * (tick_size * 1.45)).clamp(44.0, 260.0);
    let min_bars_h = 72.0;
    let min_attr_h = (n_attr as f64) * 76.0;
    let min_height = min_matrix_h + min_bars_h + min_attr_h + 44.0;
    (min_width.max(220.0), min_height.max(180.0))
}

fn rect_polygon(rect: PixelRect) -> [Point2D; 4] {
    [
        Point2D::new(rect.x0, rect.y0),
        Point2D::new(rect.x1, rect.y0),
        Point2D::new(rect.x1, rect.y1),
        Point2D::new(rect.x0, rect.y1),
    ]
}

#[derive(Debug, Clone)]
struct BarRectItem {
    rect: PixelRect,
    fill: Color,
    side: ElementSide,
    member_key: MemberKey,
    group_key: GroupKey,
    source_members: Option<Arc<SourceMembers>>,
    member_rows: Option<Arc<SourceRows>>,
}

#[derive(Debug, Clone)]
struct MatrixDotItem {
    center: Point2D,
    radius: u32,
    fill: Color,
    member_key: MemberKey,
    group_key: GroupKey,
    source_members: Option<Arc<SourceMembers>>,
    member_rows: Option<Arc<SourceRows>>,
}

#[derive(Debug, Clone)]
struct ConnectorItem {
    points: [Point2D; 2],
    color: Color,
    width: f32,
    member_key: MemberKey,
    group_key: GroupKey,
    source_members: Option<Arc<SourceMembers>>,
    member_rows: Option<Arc<SourceRows>>,
}

#[derive(Debug, Clone)]
struct ChromeLine {
    points: [Point2D; 2],
    style: LineStyle,
}

#[derive(Debug, Clone)]
struct ChromeBox {
    rect: PixelRect,
    style: FillStyle,
}

#[derive(Debug)]
pub(crate) struct UpsetPayload {
    chrome_boxes: Vec<ChromeBox>,
    chrome_lines: Vec<ChromeLine>,
    chrome_texts: Vec<PlacedText>,
    bars: Vec<BarRectItem>,
    connectors: Vec<ConnectorItem>,
    points: Vec<MatrixDotItem>,
}

impl UpsetPayload {
    pub(crate) fn draw(
        &self,
        owner: &crate::layout::PanelPath,
        backend: &mut dyn Backend,
    ) -> Result<()> {
        use crate::{elements::LayerSlot, layout::PaintRole, render::backend::with_paint};

        // 1. Chrome: row stripes, gridlines, spines, ticks, labels, axis titles.
        let chrome_tag = PrimaryMarkTag::chrome();
        with_paint(backend, owner, PaintRole::Axes, None, |b| {
            with_mark_tag(b, &chrome_tag, |b| {
                for box_item in &self.chrome_boxes {
                    b.draw_polygon(&rect_polygon(box_item.rect), &box_item.style)?;
                }
                for line in &self.chrome_lines {
                    b.draw_line(&line.points, &line.style)?;
                }
                for text in &self.chrome_texts {
                    text.draw(b)?;
                }
                Ok(())
            })
        })?;

        // 2-4. Scientific marks: intersection/set bars, connectors, and matrix points.
        with_paint(
            backend,
            owner,
            PaintRole::Body,
            Some(LayerSlot::Primary),
            |b| {
                for bar in &self.bars {
                    let mut tag = PrimaryMarkTag::role(ElementRole::Bar)
                        .with_side(bar.side)
                        .with_group(Some(bar.group_key.clone()))
                        .with_member(bar.member_key.clone());
                    tag.panel_override = Some(owner.clone());
                    if let Some(sm) = &bar.source_members {
                        tag.source_members = Some(Arc::clone(sm));
                    }
                    if let Some(mr) = &bar.member_rows {
                        tag.member_rows = Some(Arc::clone(mr));
                    }
                    let style = FillStyle::new(bar.fill, Color::TRANSPARENT, 0.0);
                    with_mark_tag(b, &tag, |b| b.draw_polygon(&rect_polygon(bar.rect), &style))?;
                }

                for conn in &self.connectors {
                    let mut tag = PrimaryMarkTag::role(ElementRole::Connector)
                        .with_group(Some(conn.group_key.clone()))
                        .with_member(conn.member_key.clone());
                    tag.panel_override = Some(owner.clone());
                    if let Some(sm) = &conn.source_members {
                        tag.source_members = Some(Arc::clone(sm));
                    }
                    if let Some(mr) = &conn.member_rows {
                        tag.member_rows = Some(Arc::clone(mr));
                    }
                    let style = LineStyle {
                        color: conn.color,
                        width: conn.width,
                        pattern: LinePattern::Solid,
                    };
                    with_mark_tag(b, &tag, |b| b.draw_line(&conn.points, &style))?;
                }

                for dot in &self.points {
                    let mut tag = PrimaryMarkTag::role(ElementRole::Point)
                        .with_group(Some(dot.group_key.clone()))
                        .with_member(dot.member_key.clone());
                    tag.panel_override = Some(owner.clone());
                    if let Some(sm) = &dot.source_members {
                        tag.source_members = Some(Arc::clone(sm));
                    }
                    tag.member_rows.clone_from(&dot.member_rows);
                    let style = PointStyle {
                        color: dot.fill,
                        radius: dot.radius,
                        outline: None,
                        shape: PointShape::Circle,
                    };
                    with_mark_tag(b, &tag, |b| b.draw_scatter(&[dot.center], &style))?;
                }

                Ok(())
            },
        )
    }

    fn record_geometry(&self, geometry: &mut GeometrySnapshot) -> Result<()> {
        for box_item in &self.chrome_boxes {
            geometry.polygon(&rect_polygon(box_item.rect), &box_item.style, None)?;
        }
        for bar in &self.bars {
            let style = FillStyle::new(bar.fill, Color::TRANSPARENT, 0.0);
            geometry.polygon(&rect_polygon(bar.rect), &style, None)?;
        }
        for line in &self.chrome_lines {
            geometry.line(&line.points, &line.style, None)?;
        }
        for conn in &self.connectors {
            let style = LineStyle {
                color: conn.color,
                width: conn.width,
                pattern: LinePattern::Solid,
            };
            geometry.line(&conn.points, &style, None)?;
        }
        for dot in &self.points {
            let style = PointStyle {
                color: dot.fill,
                radius: dot.radius,
                outline: None,
                shape: PointShape::Circle,
            };
            geometry.scatter_with_clip(&[dot.center], &style, None)?;
        }
        for text in &self.chrome_texts {
            geometry.text(text.placement, &text.plan, None)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct AxisTickItem {
    frac: f64,
    label: String,
}

fn max_quantities(
    evaluated: &EvaluatedSetMembership,
    displayed_indices: &[usize],
) -> (SetQuantity, SetQuantity) {
    let zero_qty = || {
        if evaluated.algebra.is_mass {
            SetQuantity::Mass(0.0)
        } else {
            SetQuantity::Count(BigInt::zero())
        }
    };
    let max_inter_qty = displayed_indices
        .iter()
        .map(|&idx| &evaluated.intersections[idx].quantity)
        .fold(zero_qty(), |acc, q| match (&acc, q) {
            (SetQuantity::Count(a), SetQuantity::Count(b)) => {
                SetQuantity::Count(if b > a { b.clone() } else { a.clone() })
            }
            (SetQuantity::Mass(a), SetQuantity::Mass(b)) => SetQuantity::Mass(a.max(*b)),
            _ => acc,
        });
    let max_set_qty = evaluated
        .algebra
        .set_totals
        .iter()
        .fold(zero_qty(), |acc, q| match (&acc, q) {
            (SetQuantity::Count(a), SetQuantity::Count(b)) => {
                SetQuantity::Count(if b > a { b.clone() } else { a.clone() })
            }
            (SetQuantity::Mass(a), SetQuantity::Mass(b)) => SetQuantity::Mass(a.max(*b)),
            _ => acc,
        });
    (max_inter_qty, max_set_qty)
}

fn choose_integer_step(max_big: &BigInt, target_steps: usize) -> BigInt {
    let target = target_steps.max(1);
    let max_ticks = target + 2;
    let raw = (max_big + BigInt::from(target as u64 - 1)) / BigInt::from(target as u64);
    let raw_digits = raw.to_string().len();
    let p0 = raw_digits.saturating_sub(1);
    let ten = BigInt::from(10u8);

    let mut best: Option<(BigInt, usize, bool)> = None;
    for p in p0.saturating_sub(1)..=p0 + 1 {
        let base = ten.pow(p as u32);
        for factor in [1u64, 2, 5] {
            let step = &base * BigInt::from(factor);
            if !step.is_positive() {
                continue;
            }
            let n_steps = max_big / &step;
            if !n_steps.is_positive() || n_steps > BigInt::from(max_ticks as u64) {
                continue;
            }
            let count = n_steps.to_string().parse::<usize>().unwrap_or(max_ticks) + 1;
            let dist = count.abs_diff(target + 1);
            let exact_top = (max_big % &step).is_zero();
            let better = match &best {
                None => true,
                Some((best_step, best_dist, best_exact)) => {
                    dist < *best_dist
                        || (dist == *best_dist && exact_top && !*best_exact)
                        || (dist == *best_dist && exact_top == *best_exact && step < *best_step)
                }
            };
            if better {
                best = Some((step, dist, exact_top));
            }
        }
    }
    if let Some((step, _, _)) = best {
        step
    } else if max_big <= &BigInt::from(max_ticks as u64) {
        BigInt::from(1u8)
    } else {
        max_big.clone()
    }
}

fn format_integer_tick_group(values: &[BigInt]) -> Result<Vec<String>> {
    use crate::numeric::{
        decimal::{NumericNotation, ResolvedFormat, ResolvedPrecision, TrailingZeros},
        operand::Operand,
        power::certified::PowerFormatter,
        set::labels_distinguish,
    };
    let operands: Vec<Operand> = values
        .iter()
        .map(|v| Ok(Operand::Integer(bigint_to_exact(v)?)))
        .collect::<Result<_>>()?;
    let max_digits = values
        .iter()
        .map(|v| v.to_string().len())
        .max()
        .unwrap_or(1);
    let mut pf = PowerFormatter::default();
    if max_digits <= 7 {
        let fmt = ResolvedFormat {
            precision: ResolvedPrecision::Fractional(0),
            ..ResolvedFormat::default()
        };
        return operands.iter().map(|op| op.format(&fmt, &mut pf)).collect();
    }
    let mut order: Vec<usize> = (0..operands.len()).collect();
    for sig in 3u8..=17 {
        let fmt = ResolvedFormat {
            notation: NumericNotation::Scientific,
            precision: ResolvedPrecision::Significant(sig),
            trailing_zeros: TrailingZeros::Trim,
            ..ResolvedFormat::default()
        };
        let labels: Vec<String> = operands
            .iter()
            .map(|op| op.format(&fmt, &mut pf))
            .collect::<Result<_>>()?;
        if labels_distinguish(&operands, &labels, &mut order)? {
            return Ok(labels);
        }
    }
    let fallback = ResolvedFormat {
        precision: ResolvedPrecision::Fractional(0),
        ..ResolvedFormat::default()
    };
    operands
        .iter()
        .map(|op| op.format(&fallback, &mut pf))
        .collect()
}

fn compute_quantity_ticks(max_qty: &SetQuantity, target_steps: usize) -> Result<Vec<AxisTickItem>> {
    match max_qty {
        SetQuantity::Count(max_big) => {
            if !max_big.is_positive() {
                return Ok(vec![AxisTickItem {
                    frac: 0.0,
                    label: "0".to_owned(),
                }]);
            }
            let step = choose_integer_step(max_big, target_steps);
            let mut vals = Vec::new();
            let mut cur = BigInt::zero();
            while &cur <= max_big {
                vals.push(cur.clone());
                cur += &step;
            }
            let labels = format_integer_tick_group(&vals)?;
            let mut out = Vec::with_capacity(vals.len());
            for (val, label) in vals.iter().zip(labels) {
                let frac = bigint_ratio_to_f64(val, max_big)?;
                out.push(AxisTickItem { frac, label });
            }
            Ok(out)
        }
        SetQuantity::Mass(max_f) => {
            if *max_f <= 0.0 || !max_f.is_finite() {
                return Ok(vec![AxisTickItem {
                    frac: 0.0,
                    label: "0".to_owned(),
                }]);
            }
            let steps = target_steps.max(1);
            let vals =
                crate::layout::panel::adaptive_positions((0.0, *max_f), steps, steps + 4, true)?
                    .unwrap_or_else(|| vec![0.0, *max_f]);
            let labels = crate::numeric::profiles::format_automatic_values(&vals)?;
            let mut out = Vec::with_capacity(vals.len());
            for (val, label) in vals.into_iter().zip(labels) {
                let frac = crate::numeric::mapping::normalized_fraction((0.0, *max_f), val)?;
                out.push(AxisTickItem { frac, label });
            }
            Ok(out)
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "maps one UpSet chrome text item into a PlacedText via the canonical text planner"
)]
fn make_placed_text(
    theme: &TextRequestContext<'_, '_>,
    content: &str,
    x: f64,
    y: f64,
    role: &crate::theme::TextTheme,
    anchor: TextAnchor,
    rotation_deg: f64,
    scope: &crate::layout::fit::FitScope,
) -> std::result::Result<PlacedText, PlanError> {
    let alignment = match anchor {
        TextAnchor::Start => PhysicalTextAlignment::Start,
        TextAnchor::Middle => PhysicalTextAlignment::Center,
        TextAnchor::End => PhysicalTextAlignment::End,
    };
    let plan = theme.plan_text_quanta_scoped(
        content,
        TextAppearance::from(role),
        i64::MAX,
        alignment,
        "upset label",
        TextDirection::LeftToRight,
        scope,
    )?;
    Ok(PlacedText::middle(
        plan,
        Point2D::new(x, y),
        anchor,
        rotation_deg,
    )?)
}

pub(crate) fn measure(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let theme = request;
    theme.text.prepared_font_environment()?;
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Upset(marks) => Some(marks),
        _ => None,
    })
    .ok_or_else(|| Error::Render("upset requires root-prepared semantics".into()))?;

    let outer = context.assignment.local.body;
    let k = prepared.set_keys.len();
    let d = prepared.displayed_indices.len();
    let select_rows = |slots: Option<&[usize]>| {
        slots
            .zip(chart.source_row_map())
            .map(|(slots, ids)| ids.select(slots).map(Arc::new))
            .transpose()
    };
    let n_attr = chart.payload.upset_attributes.len();

    let tick_role = theme.typography.get_axes().get_tick_label();
    let title_role = theme.typography.get_axes().get_axis_title();
    let tick_font = tick_role.get_font_size().max(8.0);
    let title_font = title_role.get_font_size().max(9.0);
    let scope = context.fit_scope();

    // Measure widest set label to reserve the middle label gutter cleanly.
    let mut max_set_label_w = 24.0_f64;
    for label in &prepared.set_labels {
        let plan = theme.plan_text_quanta_scoped(
            label,
            TextAppearance::from(tick_role),
            i64::MAX,
            PhysicalTextAlignment::Center,
            "upset set label",
            TextDirection::LeftToRight,
            scope,
        )?;
        max_set_label_w = max_set_label_w.max(plan.occupied_size().0);
    }
    let label_gutter_w = (max_set_label_w + 14.0).min(outer.width() * 0.28);

    // Compute maximum displayed intersection quantity & maximum full marginal set quantity.
    let (max_inter_qty, max_set_qty) =
        max_quantities(&prepared.evaluated, &prepared.displayed_indices);

    // Measure initial tick candidates to size gutters cleanly before thinning for overlap.
    let mut inter_ticks = compute_quantity_ticks(&max_inter_qty, 4)?;
    let mut set_ticks = compute_quantity_ticks(&max_set_qty, 2)?;

    let mut max_inter_tick_w = 18.0_f64;
    for tick in &inter_ticks {
        let plan = theme.plan_text_quanta_scoped(
            &tick.label,
            TextAppearance::from(tick_role),
            i64::MAX,
            PhysicalTextAlignment::End,
            "upset inter tick",
            TextDirection::LeftToRight,
            scope,
        )?;
        max_inter_tick_w = max_inter_tick_w.max(plan.occupied_size().0);
    }
    let mut max_set_tick_w = 16.0_f64;
    for tick in &set_ticks {
        let plan = theme.plan_text_quanta_scoped(
            &tick.label,
            TextAppearance::from(tick_role),
            i64::MAX,
            PhysicalTextAlignment::Center,
            "upset set tick",
            TextDirection::LeftToRight,
            scope,
        )?;
        max_set_tick_w = max_set_tick_w.max(plan.occupied_size().0);
    }

    let max_left_pad = outer.width() * 0.14;
    if max_left_pad < 12.0 {
        return Err(scope
            .failure(
                FitKind::SpecializedGeometry,
                "UpSet body too narrow for axis padding",
            )
            .into());
    }
    let left_pad = (max_set_tick_w * 0.5 + 8.0).clamp(12.0, max_left_pad);
    let right_pad = 12.0;
    let top_pad = 10.0;
    let bottom_axis_h = tick_font + title_font + 22.0;
    let row_gap = 12.0;
    let attr_gap = 10.0;

    let usable_w = outer.width() - left_pad - right_pad;
    let min_inter_axis_gutter = max_inter_tick_w + title_font + 18.0;
    let set_bar_w = (usable_w * 0.24).clamp(48.0, 160.0);
    let left_block_w = (set_bar_w + label_gutter_w)
        .max(min_inter_axis_gutter)
        .min(usable_w * 0.52);
    let set_bar_x0 = outer.x0 + left_pad;
    let set_bar_x1 = set_bar_x0 + (left_block_w - label_gutter_w).max(32.0);
    let inter_x0 = set_bar_x0 + left_block_w;
    let inter_x1 = outer.x1 - right_pad;
    if inter_x1 - inter_x0 < 40.0 || set_bar_x1 >= inter_x0 {
        return Err(scope
            .failure(
                FitKind::SpecializedGeometry,
                "UpSet body too narrow for bars and labels",
            )
            .into());
    }

    // Measure the rotated title once, before dividing height between
    // the matrix and bars. Only its vertical translation depends on that split.
    let [set_axis_title, inter_axis_title] = prepared.axis_titles();
    let inter_title = make_placed_text(
        theme,
        &inter_axis_title,
        (inter_x0 - max_inter_tick_w - 10.0 - title_font * 0.5).max(outer.x0 + title_font * 0.75),
        0.0,
        title_role,
        TextAnchor::Middle,
        90.0,
        scope,
    )?;
    let inter_bounds =
        crate::layout::text::placement::footprint(inter_title.placement, &inter_title.plan)?;

    let usable_h = (outer.height() - top_pad - bottom_axis_h).max(80.0);
    let total_attr_gaps = if n_attr > 0 {
        (n_attr as f64) * attr_gap
    } else {
        0.0
    };
    let matrix_share = if n_attr > 0 { 0.28 } else { 0.36 };
    let bars_share = if n_attr > 0 { 0.30 } else { 0.64 };
    let avail_h = (usable_h - row_gap - total_attr_gaps).max(60.0);
    let matrix_h = (avail_h * matrix_share).clamp(36.0, (k as f64) * 28.0 + 16.0);
    let matrix_limit = outer.height() - bottom_axis_h - inter_bounds.height();
    if matrix_limit < matrix_h.min((k as f64 * tick_font * 1.45).max(36.0)) {
        return Err(scope
            .failure(
                FitKind::Text,
                "UpSet intersection axis title exceeds available height",
            )
            .into());
    }
    let matrix_h = matrix_h.min(matrix_limit);
    let remaining_h = (avail_h - matrix_h).max(40.0);
    let (bars_h, single_attr_h) = if n_attr > 0 {
        let b_h = (remaining_h * (bars_share / (1.0 - matrix_share))).max(36.0);
        let a_h = ((remaining_h - b_h) / (n_attr as f64)).max(36.0);
        (b_h, a_h)
    } else {
        (remaining_h, 0.0)
    };

    // Layout coordinates (y0 = bottom, y1 = top; y increases upward).
    let matrix_y0 = outer.y0 + bottom_axis_h;
    let matrix_y1 = matrix_y0 + matrix_h;
    let inter_y0 = matrix_y1 + row_gap;
    let inter_y1 = inter_y0 + bars_h;

    let mut attribute_rects = Vec::with_capacity(n_attr);
    let mut cur_y0 = inter_y1 + attr_gap;
    for _ in 0..n_attr {
        let cur_y1 = (cur_y0 + single_attr_h).min(outer.y1 - top_pad);
        let attr_x0 = (inter_x0 - 44.0).max(outer.x0 + 4.0);
        attribute_rects.push(PixelRect::new(attr_x0, inter_x1, cur_y0, cur_y1));
        cur_y0 = cur_y1 + attr_gap;
    }

    let inter_rect = PixelRect::new(inter_x0, inter_x1, inter_y0, inter_y1);
    let matrix_rect = PixelRect::new(inter_x0, inter_x1, matrix_y0, matrix_y1);
    let set_bar_rect = PixelRect::new(set_bar_x0, set_bar_x1, matrix_y0, matrix_y1);

    // Select highest non-overlapping tick density against actual measured pixel spans.
    for steps in [4usize, 3, 2, 1] {
        let candidate = compute_quantity_ticks(&max_inter_qty, steps)?;
        let mut heights = Vec::with_capacity(candidate.len());
        for tick in &candidate {
            let plan = theme.plan_text_quanta_scoped(
                &tick.label,
                TextAppearance::from(tick_role),
                i64::MAX,
                PhysicalTextAlignment::End,
                "upset inter tick",
                TextDirection::LeftToRight,
                scope,
            )?;
            heights.push(plan.occupied_size().1);
        }
        let fits = candidate.windows(2).enumerate().all(|(i, w)| {
            let dy = (w[1].frac - w[0].frac) * inter_rect.height();
            dy >= (heights[i] + heights[i + 1]) * 0.5 + 2.0
        });
        inter_ticks = candidate;
        if fits || steps == 1 {
            break;
        }
    }
    for steps in [3usize, 2, 1] {
        let candidate = compute_quantity_ticks(&max_set_qty, steps)?;
        let mut widths = Vec::with_capacity(candidate.len());
        for tick in &candidate {
            let plan = theme.plan_text_quanta_scoped(
                &tick.label,
                TextAppearance::from(tick_role),
                i64::MAX,
                PhysicalTextAlignment::Center,
                "upset set tick",
                TextDirection::LeftToRight,
                scope,
            )?;
            widths.push(plan.occupied_size().0);
        }
        let fits = candidate.windows(2).enumerate().all(|(i, w)| {
            let dx = (w[1].frac - w[0].frac) * set_bar_rect.width();
            dx >= (widths[i] + widths[i + 1]) * 0.5 + 4.0
        });
        set_ticks = candidate;
        if fits || steps == 1 {
            break;
        }
    }

    let mut chrome_boxes = Vec::new();
    let mut chrome_lines = Vec::new();
    let mut chrome_texts = Vec::new();
    let mut bars = Vec::new();
    let mut connectors = Vec::new();
    let mut points = Vec::new();

    let spine_style = theme.axes.get_frame().map_or_else(
        || LineStyle {
            color: Color::rgb(70, 75, 85),
            width: 0.9,
            pattern: LinePattern::Solid,
        },
        |frame| {
            let stroke = frame.get_stroke();
            LineStyle {
                color: stroke.get_color(),
                width: stroke.get_width().max(0.8),
                pattern: stroke.get_pattern(),
            }
        },
    );
    let grid_color = theme.axes.get_grid().map_or(
        Color::rgb(220, 224, 230),
        crate::theme::StrokeTheme::get_color,
    );
    let grid_style = LineStyle {
        color: grid_color,
        width: 0.6,
        pattern: LinePattern::Solid,
    };
    let accents = AccentColors::resolve(theme.marks.get_accents(), 1)?;
    let accent_color = color_from_rgb(accents.color(0)?);
    let inactive_dot_color = Color::rgb(212, 216, 222);
    let stripe_color = Color::rgb(244, 246, 249);

    let row_step = matrix_rect.height() / (k.max(1) as f64);
    let row_cy = |row: usize| -> f64 { matrix_rect.y1 - (row as f64 + 0.5) * row_step };

    // Alternating subtle row stripes across matrix.
    for row in 0..k {
        if row % 2 == 1 {
            let y_top = matrix_rect.y1 - (row as f64) * row_step;
            let y_bot = y_top - row_step;
            chrome_boxes.push(ChromeBox {
                rect: PixelRect::new(matrix_rect.x0, matrix_rect.x1, y_bot, y_top),
                style: FillStyle::new(stripe_color, Color::TRANSPARENT, 0.0),
            });
        }
    }

    // Set size bars (horizontal, growing leftward from set_bar_rect.x1) and set labels.
    let min_bar_ink_px: f64 = 1.0 / 1024.0;
    let set_bar_thickness = (row_step * 0.62).clamp(4.0, 18.0);
    for row in 0..k {
        let cy = row_cy(row);
        let qty = &prepared.evaluated.algebra.set_totals[row];
        if qty.is_positive() {
            let frac = qty.ratio_to_max(&max_set_qty)?;
            let bar_len = (frac * set_bar_rect.width()).max(0.0);
            let rect = PixelRect::new(
                set_bar_rect.x1 - bar_len,
                set_bar_rect.x1,
                cy - set_bar_thickness * 0.5,
                cy + set_bar_thickness * 0.5,
            );
            let poly = rect_polygon(rect);
            let poly_arr: [[f64; 2]; 4] = poly.map(|p| [p.x, p.y]);
            if bar_len < min_bar_ink_px || !crate::numeric::binary::has_nonzero_area(&poly_arr)? {
                return Err(Error::Render(
                    format!(
                        "upset: strictly positive set bar for {:?} collapses below spatial quantization",
                        prepared.set_keys[row]
                    )
                    .into(),
                )
                .into());
            }

            let set_key = prepared.set_keys[row].clone();
            let group_key = GroupKey::single(set_key);
            let member_key = MemberKey::aggregate(group_key.clone())?;
            let sm = prepared
                .result
                .set_members()
                .get(row)
                .and_then(Clone::clone)
                .map(Arc::new);
            let member_rows = select_rows(
                prepared
                    .evaluated
                    .algebra
                    .set_member_rows
                    .as_ref()
                    .map(|sets| sets[row].as_slice()),
            )?;

            bars.push(BarRectItem {
                rect,
                fill: accent_color,
                side: ElementSide::Left,
                member_key,
                group_key,
                source_members: sm,
                member_rows,
            });
        }

        let label_x = (set_bar_rect.x1 + matrix_rect.x0) * 0.5;
        chrome_texts.push(make_placed_text(
            theme,
            &prepared.set_labels[row],
            label_x,
            cy,
            tick_role,
            TextAnchor::Middle,
            0.0,
            scope,
        )?);
    }

    // Set-size horizontal axis (below set_bar_rect, 0 on right -> max on left).
    chrome_lines.push(ChromeLine {
        points: [
            Point2D::new(set_bar_rect.x0, set_bar_rect.y0),
            Point2D::new(set_bar_rect.x1, set_bar_rect.y0),
        ],
        style: spine_style.clone(),
    });
    for tick in &set_ticks {
        let tx = set_bar_rect.x1 - tick.frac * set_bar_rect.width();
        chrome_lines.push(ChromeLine {
            points: [
                Point2D::new(tx, set_bar_rect.y0),
                Point2D::new(tx, set_bar_rect.y0 - 4.0),
            ],
            style: spine_style.clone(),
        });
        chrome_texts.push(make_placed_text(
            theme,
            &tick.label,
            tx,
            set_bar_rect.y0 - tick_font * 0.65 - 5.0,
            tick_role,
            TextAnchor::Middle,
            0.0,
            scope,
        )?);
    }
    let set_title = make_placed_text(
        theme,
        &set_axis_title,
        (set_bar_rect.x0 + set_bar_rect.x1) * 0.5,
        set_bar_rect.y0 - tick_font - title_font * 0.6 - 9.0,
        title_role,
        TextAnchor::Middle,
        0.0,
        scope,
    )?;
    // The title can use the full strip below the ticks, even when the
    // marginal bars have reached their maximum width.
    let bounds = crate::layout::text::placement::footprint(set_title.placement, &set_title.plan)?;
    if bounds.width() > outer.width() {
        return Err(scope
            .failure(
                FitKind::Text,
                "UpSet set axis title exceeds available width",
            )
            .into());
    }
    let dx = (outer.x0 - bounds.x0).max(0.0).min(outer.x1 - bounds.x1);
    chrome_texts.push(set_title.shifted(dx, 0.0));

    // Intersection y-axis (left of inter_rect, 0 at bottom -> max at top).
    chrome_lines.push(ChromeLine {
        points: [
            Point2D::new(inter_rect.x0, inter_rect.y0),
            Point2D::new(inter_rect.x0, inter_rect.y1),
        ],
        style: spine_style.clone(),
    });
    chrome_lines.push(ChromeLine {
        points: [
            Point2D::new(inter_rect.x0, inter_rect.y0),
            Point2D::new(inter_rect.x1, inter_rect.y0),
        ],
        style: spine_style.clone(),
    });
    for tick in &inter_ticks {
        let ty = inter_rect.y0 + tick.frac * inter_rect.height();
        if tick.frac > 0.0 {
            chrome_lines.push(ChromeLine {
                points: [
                    Point2D::new(inter_rect.x0, ty),
                    Point2D::new(inter_rect.x1, ty),
                ],
                style: grid_style.clone(),
            });
        }
        chrome_lines.push(ChromeLine {
            points: [
                Point2D::new(inter_rect.x0 - 4.0, ty),
                Point2D::new(inter_rect.x0, ty),
            ],
            style: spine_style.clone(),
        });
        chrome_texts.push(make_placed_text(
            theme,
            &tick.label,
            inter_rect.x0 - 6.0,
            ty,
            tick_role,
            TextAnchor::End,
            0.0,
            scope,
        )?);
    }
    // Keep the usual center unless the rotated title needs the space
    // alongside the attribute panels. Stay clear of both panels and ticks.
    let dy = ((inter_rect.y0 + inter_rect.y1) * 0.5)
        .max(matrix_rect.y1 - inter_bounds.y0)
        .min(outer.y1 - inter_bounds.y1);
    let mut right = inter_x0 - max_inter_tick_w - 6.0;
    if let Some(panel) = attribute_rects.first() {
        if inter_bounds.y1 + dy > panel.y0 {
            right = right.min(panel.x0);
        }
    }
    if inter_bounds.width() > right - outer.x0 {
        return Err(scope
            .failure(
                FitKind::Text,
                "UpSet intersection axis title exceeds available gutter",
            )
            .into());
    }
    let dx = (outer.x0 - inter_bounds.x0)
        .max(0.0)
        .min(right - inter_bounds.x1);
    chrome_texts.push(inter_title.shifted(dx, dy));

    // Intersection bars, membership matrix points, and vertical connectors.
    if d > 0 {
        let col_step = inter_rect.width() / (d as f64);
        let bar_w = (col_step * 0.62).clamp(4.0, 32.0);
        let dot_r_f = (col_step.min(row_step) * 0.28).clamp(2.5, 7.5);
        let dot_r = (dot_r_f.round() as u32).max(2);
        let conn_w = (dot_r_f * 0.45).clamp(1.2, 3.0) as f32;

        for (col_pos, &inter_idx) in prepared.displayed_indices.iter().enumerate() {
            let item = &prepared.evaluated.intersections[inter_idx];
            let cx = inter_rect.x0 + (col_pos as f64 + 0.5) * col_step;

            let tuple_key = RawKey::Tuple(item.keys.to_vec());
            let group_key = GroupKey::single(tuple_key.clone());
            let agg_member = MemberKey::aggregate(group_key.clone())?;
            let sm = prepared
                .result
                .members()
                .get(inter_idx)
                .and_then(Clone::clone)
                .map(Arc::new);
            let member_rows = select_rows(item.member_rows.as_deref())?;

            // 1. Intersection size bar (skip degenerate zero-area bars; diagnose sub-pixel positive ink)
            if item.quantity.is_positive() {
                let frac = item.quantity.ratio_to_max(&max_inter_qty)?;
                let bar_h = (frac * inter_rect.height()).max(0.0);
                let rect = PixelRect::new(
                    cx - bar_w * 0.5,
                    cx + bar_w * 0.5,
                    inter_rect.y0,
                    inter_rect.y0 + bar_h,
                );
                let poly = rect_polygon(rect);
                let poly_arr: [[f64; 2]; 4] = poly.map(|p| [p.x, p.y]);
                if bar_h < min_bar_ink_px || !crate::numeric::binary::has_nonzero_area(&poly_arr)? {
                    return Err(Error::Render(
                        "upset: strictly positive intersection bar collapses below spatial quantization"
                            .into(),
                    )
                    .into());
                }
                bars.push(BarRectItem {
                    rect,
                    fill: accent_color,
                    side: ElementSide::Upper,
                    member_key: agg_member.clone(),
                    group_key: group_key.clone(),
                    source_members: sm.clone(),
                    member_rows: member_rows.clone(),
                });
            }

            // 2. Vertical connector linking active sets when degree >= 2
            if item.subset.len() >= 2 {
                let first_row = item.subset[0];
                let last_row = *item.subset.last().expect("non-empty subset");
                connectors.push(ConnectorItem {
                    points: [
                        Point2D::new(cx, row_cy(first_row)),
                        Point2D::new(cx, row_cy(last_row)),
                    ],
                    color: accent_color,
                    width: conn_w,
                    member_key: agg_member,
                    group_key: group_key.clone(),
                    source_members: sm.clone(),
                    member_rows: member_rows.clone(),
                });
            }

            // 3. Matrix dots (one real Point per set row)
            for row in 0..k {
                let active = item.subset.binary_search(&row).is_ok();
                let cell_key = MemberKey::cell(prepared.set_keys[row].clone(), tuple_key.clone())?;
                points.push(MatrixDotItem {
                    center: Point2D::new(cx, row_cy(row)),
                    radius: dot_r,
                    fill: if active {
                        accent_color
                    } else {
                        inactive_dot_color
                    },
                    member_key: cell_key,
                    group_key: group_key.clone(),
                    source_members: if active { sm.clone() } else { None },
                    member_rows: if active { member_rows.clone() } else { None },
                });
            }
        }
    }

    let payload = UpsetPayload {
        chrome_boxes,
        chrome_lines,
        chrome_texts,
        bars,
        connectors,
        points,
    };
    let mut geometry = GeometrySnapshot::new();
    payload.record_geometry(&mut geometry)?;

    let mark_plan = Arc::new(crate::layout::interior::SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Upset(payload),
        geometry,
    });

    let layout = Layout {
        projection: Projection::new(
            (0.0, d.max(1) as f64),
            (0.0, k.max(1) as f64),
            outer.as_tuple(),
        ),
        ..Layout::envelope(outer)
    };

    let mut result = PlotRenderResult::new(layout, None).with_self_managed_decorations();
    result.x_domain = crate::spec::AxisDomain::Categorical;
    result.y_domain = crate::spec::AxisDomain::Continuous;
    result.marks = Some(mark_plan);
    result.upset_attribute_rects = attribute_rects;
    Ok(result)
}
