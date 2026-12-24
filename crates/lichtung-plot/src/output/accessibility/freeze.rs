//! Join retained commands with closed paint and text ownership. Command
//! indices remain private: a device can split one command into many marks.
use super::{
    capture::{Owner, Plan},
    AccessibilityIssue as Issue, AccessibilityNode as Node, AccessibilityReport,
    AccessibilityRole as Role, Tree,
};
use crate::{
    composition::{FrozenBase, FrozenComposition, PlacedContent},
    coordinates::AxisRef,
    guides::GuideTextRole,
    layout::{LayoutRole, PaintBatch, PaintRole, PanelPath},
    orchestrator::TextReplayPlan,
    output::{Command, Commands},
    render::{
        primitives::{CanonicalMarkers, CanonicalPlannedText, CanonicalTextPayload},
        svg_backend::SvgOutlinePlan,
    },
    text::target::{AxisText, GuideText, LayoutTextSlot as Slot},
    Result,
};
use std::{collections::HashMap, sync::Arc};

impl AccessibilityReport {
    pub(crate) fn freeze(source: &SvgOutlinePlan, plan: Option<&TextReplayPlan>) -> Result<Self> {
        let mut tree = match source {
            SvgOutlinePlan::Composed(composition) => Tree::composed(composition)?,
            SvgOutlinePlan::Ready(native) => Native::freeze(&native.commands, plan)?,
        };
        // Index spans after all placement rebasing, once per occurrence.
        for node in &tree.nodes {
            let (anchor, span) = match node.role {
                Role::ColumnHeader => (node.column, node.span[1]),
                Role::RowHeader => (node.row, node.span[0]),
                _ => continue,
            };
            if let Some((table, start)) = node.parent.zip(anchor) {
                for at in start..start + span {
                    crate::operation::check()?;
                    tree.headers.insert((table, node.role, at), node.index);
                }
            }
        }
        Ok(Self(Arc::new(tree)))
    }
}

impl Node {
    fn new(role: Role, panel: PanelPath) -> Self {
        Self {
            index: 0,
            parent: None,
            children: Vec::new(),
            role,
            panel,
            batch: None,
            layer: None,
            axis: None,
            guide: None,
            scale: None,
            label: None,
            alt: None,
            issue: None,
            placement: None,
            markers: 0,
            summaries: Vec::new(),
            row: None,
            column: None,
            span: [1, 1],
        }
    }

    fn describe(&mut self, alt: Option<Arc<str>>) {
        if alt.as_deref().is_some_and(|s| s.trim().is_empty()) {
            self.issue = Some(Issue::EmptyDescription);
        }
        self.alt = alt;
    }

    fn read(&mut self, text: &CanonicalPlannedText) {
        let value = match &text.0.reading {
            Some(reading) if reading.missing => {
                self.issue = Some(Issue::UnlabelledFormula);
                return;
            }
            Some(reading) => reading.text.as_str(),
            None => text.0.text.original_source(),
        };
        self.label = Some(Arc::from(value));
    }
}

impl Tree {
    fn new() -> Self {
        Self {
            nodes: vec![Node::new(Role::Figure, PanelPath::root())],
            headers: HashMap::new(),
            commands: Default::default(),
            placements: Vec::new(),
            image_base: None,
        }
    }

    fn add(&mut self, parent: usize, role: Role, batch: Option<&PaintBatch>) -> usize {
        let mut node = Node::new(role, self.nodes[parent].panel.clone());
        let id = self.nodes.len();
        node.index = id;
        node.parent = Some(parent);
        node.batch = batch.map(|b| b.reference().clone());
        node.layer = self.nodes[parent]
            .layer
            .or_else(|| batch.and_then(|b| b.reference().layer()));
        self.nodes.push(node);
        self.nodes[parent].children.push(id);
        id
    }

    fn image(&mut self, parent: usize, batch: Option<&PaintBatch>) -> usize {
        let id = self.add(parent, Role::Image, batch);
        self.nodes[id].issue = Some(Issue::UnlabelledImage);
        id
    }

    // Rebase each occurrence, including nested placements. No native commands
    // are duplicated; page construction uses the child report plus this base.
    fn place(
        &mut self,
        parent: usize,
        content: &PlacedContent,
        batch: Option<&PaintBatch>,
    ) -> Result<Option<usize>> {
        if content.is_empty() {
            return Ok(None);
        }
        let Some(native) = content.native_output() else {
            return Ok(Some(self.image(parent, batch)));
        };
        let base = self.nodes.len();
        let source = native.accessibility().nodes();
        crate::data::source::reserve_source(&mut self.nodes, source.len())?;
        for original in source {
            crate::operation::check()?;
            let mut node = original.clone();
            node.index += base;
            node.parent = Some(original.parent.map_or(parent, |id| id + base));
            for child in &mut node.children {
                *child += base;
            }
            self.nodes.push(node);
        }
        self.nodes[parent].children.push(base);
        Ok(Some(base))
    }

    fn composed(plan: &FrozenComposition) -> Result<Self> {
        let mut tree = Self::new();
        match &plan.base {
            FrozenBase::Native(output) => tree.nodes = output.accessibility().nodes().to_vec(),
            FrozenBase::Image(content) => tree.image_base = tree.place(0, content, None)?,
        }
        for (ordinal, placement) in plan.placements.iter().enumerate() {
            crate::operation::check()?;
            let id = if placement.clip().is_some() {
                tree.place(0, &placement.content, None)?
            } else {
                None
            };
            if let Some(id) = id {
                tree.nodes[id].placement = Some(ordinal);
            }
            tree.placements.push(id);
        }
        // Placements are read in declaration order, before the base caption.
        let mut children = std::mem::take(&mut tree.nodes[0].children);
        children.sort_by_key(|&id| tree.nodes[id].role == Role::Caption);
        tree.nodes[0].children = children;
        Ok(tree)
    }

    fn reading_order(&mut self, plan: &Plan) -> Result<()> {
        let mut pending = vec![0_usize];
        while let Some(parent) = pending.pop() {
            crate::operation::check()?;
            // A placed figure has already applied its own reading direction.
            if parent != 0 && self.nodes[parent].role == Role::Figure {
                continue;
            }
            pending.extend(&self.nodes[parent].children);
            if self.nodes[parent].children.len() < 2 {
                continue;
            }
            let mut children = std::mem::take(&mut self.nodes[parent].children);
            let rtl = !plan.directions.is_empty() && {
                let steps = self.nodes[parent].panel.steps();
                (0..=steps.len())
                    .rev()
                    .find_map(|n| plan.directions.get(&PanelPath::from_steps(&steps[..n])))
                    == Some(&crate::layout::ReadingDirection::RightToLeft)
            };
            children.sort_by_key(|&id| {
                let node = &self.nodes[id];
                let rank = match node.role {
                    Role::Heading => 0,
                    Role::Subtitle => 1,
                    Role::Header | Role::GuideTitle | Role::AxisTitle | Role::ColumnHeader => 2,
                    Role::Caption => 4,
                    _ => 3,
                };
                if let (Role::Panel, Some(crate::layout::PanelStep::Cell(row, col))) =
                    (node.role, node.panel.steps().last())
                {
                    return (
                        rank,
                        Some(*row),
                        Some(if rtl { usize::MAX - col } else { *col }),
                    );
                }
                (rank, node.row, node.column)
            });
            self.nodes[parent].children = children;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Guide {
    Section(usize),
    Scale(crate::text::target::ScaleGuide),
}

type CellKey = (usize, Role, Option<usize>, Option<usize>);
struct Native<'a> {
    tree: Tree,
    plan: &'a Plan,
    panels: HashMap<PanelPath, usize>,
    axes: HashMap<(usize, AxisRef), usize>,
    cells: HashMap<CellKey, usize>,
    guides: HashMap<(usize, Guide), usize>,
    // This temporary join uses the very same Arc, never text equality. No
    // address is exported, used for ordering or retained in the report.
    slots: HashMap<*const CanonicalTextPayload, &'a Slot>,
}

impl Native<'_> {
    fn freeze(commands: &Commands, replay: Option<&TextReplayPlan>) -> Result<Tree> {
        let empty = Plan::default();
        let plan = replay.map_or(&empty, |p| &p.semantics);
        let slots = replay
            .into_iter()
            .flat_map(|p| p.layout_texts.placed_slots())
            .map(|(text, slot)| (Arc::as_ptr(&text.0), slot))
            .collect();
        let mut native = Native {
            tree: Tree::new(),
            plan,
            panels: HashMap::from([(PanelPath::root(), 0)]),
            axes: HashMap::new(),
            cells: HashMap::new(),
            guides: HashMap::new(),
            slots,
        };
        native.tree.nodes[0].describe(plan.alt.get(&PanelPath::root()).cloned());
        let layout = replay.and_then(|p| p.layout_report.as_ref());
        if let Some(layout) = layout {
            // Build panel order from accepted layout, before paint reorders
            // paper, grid, marks, decorations and shared prose.
            let mut pending: Vec<_> = layout.nodes().iter().rev().collect();
            while let Some(node) = pending.pop() {
                crate::operation::check()?;
                if matches!(
                    node.role(),
                    LayoutRole::Panel
                        | LayoutRole::TextPanel
                        | LayoutRole::ImagePanel
                        | LayoutRole::FrozenPanel
                        | LayoutRole::AxisPanel
                ) {
                    native.panel(node.owner());
                }
                pending.extend(node.children().iter().rev());
            }
        }
        let mut batches = layout
            .into_iter()
            .flat_map(crate::layout::LayoutReport::paint_order)
            .peekable();
        let mut events = plan.events.iter().peekable();
        let mut owners = Vec::new();
        for (buffer, items) in commands.buffers.iter().enumerate() {
            let mut ids = Vec::new();
            crate::data::source::reserve_source(&mut ids, items.len())?;
            let mut group = None;
            for (offset, command) in items {
                crate::operation::check()?;
                while batches
                    .next_if(|b| (b.buffer, b.range.end) <= (buffer, *offset))
                    .is_some()
                {
                    group = None;
                }
                let batch = batches
                    .peek()
                    .copied()
                    .filter(|b| b.buffer == buffer && b.range.contains(offset));
                if buffer == 3 {
                    while let Some((_, owner)) = events.next_if(|(at, _)| at <= offset) {
                        if let Some(owner) = owner {
                            owners.push((owner, None));
                        } else {
                            owners.pop();
                        }
                    }
                }
                let id = if layout.is_some() && batch.is_none() {
                    None
                } else {
                    native.command(batch, command, &mut group, &mut owners)?
                };
                ids.push(id);
            }
            native.tree.commands[buffer] = ids;
        }
        native.tree.attach_summaries(plan)?;
        native.tree.reading_order(plan)?;
        Ok(native.tree)
    }

    fn panel(&mut self, path: &PanelPath) -> usize {
        if let Some(id) = self.panels.get(path) {
            return *id;
        }
        let mut parent = 0;
        for i in 1..=path.steps().len() {
            let prefix = PanelPath::from_steps(&path.steps()[..i]);
            parent = *self.panels.entry(prefix.clone()).or_insert_with(|| {
                let index = self.tree.add(parent, Role::Panel, None);
                let node = &mut self.tree.nodes[index];
                node.describe(self.plan.alt.get(&prefix).cloned());
                node.panel = prefix;
                index
            });
        }
        parent
    }

    fn owner(&mut self, parent: usize, owner: &Owner, batch: Option<&PaintBatch>) -> usize {
        match owner {
            Owner::Overlay { layer, name, alt } => {
                let id = self.tree.add(parent, Role::Overlay, batch);
                let node = &mut self.tree.nodes[id];
                node.layer = *layer;
                node.label.clone_from(name);
                node.describe(alt.clone());
                id
            }
            Owner::Table { alt } => {
                if alt.is_some() {
                    self.tree.nodes[parent].describe(alt.clone());
                }
                self.tree.add(parent, Role::Table, batch)
            }
            Owner::Cell {
                role,
                row,
                column,
                span,
            } => *self
                .cells
                .entry((parent, *role, *row, *column))
                .or_insert_with(|| {
                    let id = self.tree.add(parent, *role, batch);
                    let node = &mut self.tree.nodes[id];
                    node.row = *row;
                    node.column = *column;
                    node.span = *span;
                    id
                }),
        }
    }

    fn command(
        &mut self,
        batch: Option<&PaintBatch>,
        command: &Command,
        group: &mut Option<usize>,
        owners: &mut [(&Owner, Option<usize>)],
    ) -> Result<Option<usize>> {
        if matches!(
            command,
            Command::Surface(..)
                | Command::Layer(_)
                | Command::Group(..)
                | Command::Transform(_)
                | Command::Clip(_)
                | Command::PathClip(..)
                | Command::End
        ) {
            return Ok(None);
        }
        let role = batch.map(PaintBatch::role);
        if matches!(
            role,
            Some(PaintRole::Grid | PaintRole::RootSurface | PaintRole::PanelSurface)
        ) {
            return Ok(None);
        }
        let panel = batch.map_or(0, |b| self.panel(b.owner()));
        let mut parent = panel;
        if owners.is_empty() {
            let kind = match role {
                Some(PaintRole::Primary | PaintRole::Body) => Some(Role::Series),
                Some(PaintRole::Overlay) => Some(Role::Overlay),
                Some(PaintRole::Legend | PaintRole::SharedLegend) => Some(Role::Guide),
                Some(PaintRole::Significance | PaintRole::Annotation) => Some(Role::Annotation),
                _ => None,
            };
            if let Some(kind) = kind {
                parent = *group.get_or_insert_with(|| {
                    let id = self.tree.add(panel, kind, batch);
                    if kind == Role::Series {
                        self.tree.nodes[id].label =
                            self.plan.keys.get(&self.tree.nodes[panel].panel).cloned();
                    }
                    id
                });
            }
        } else {
            for (owner, id) in owners {
                parent = *id.get_or_insert_with(|| self.owner(parent, owner, batch));
            }
        }
        match command {
            Command::Fixed(content) => self.tree.place(parent, content, batch),
            Command::Image(_) => Ok(Some(self.tree.image(parent, batch))),
            Command::Text(text) => Ok(Some(self.text(parent, panel, batch, text))),
            Command::Scatter(scatter) => {
                let n = match &scatter.markers {
                    CanonicalMarkers::Circles { points, .. }
                    | CanonicalMarkers::HollowCircles { points, .. }
                    | CanonicalMarkers::Polygons { points, .. }
                    | CanonicalMarkers::HollowPolygons { points, .. }
                    | CanonicalMarkers::OpenStrokes { points, .. } => points.len(),
                };
                self.tree.nodes[parent].markers += n;
                Ok(Some(parent))
            }
            _ => Ok((parent != panel).then_some(parent)),
        }
    }

    fn text(
        &mut self,
        parent: usize,
        panel: usize,
        batch: Option<&PaintBatch>,
        text: &CanonicalPlannedText,
    ) -> usize {
        if self.tree.nodes[parent].row.is_some() || self.tree.nodes[parent].column.is_some() {
            self.tree.nodes[parent].read(text);
            return parent;
        }
        let slot = self.slots.get(&Arc::as_ptr(&text.0)).copied();
        let (role, axis) = text_role(slot);
        let guide = match slot {
            Some(Slot::Guide(section, _)) => Some(Guide::Section(*section)),
            Some(Slot::Scale(scale, _)) => Some(Guide::Scale(*scale)),
            _ => None,
        };
        let parent = if let Some(axis) = axis {
            *self.axes.entry((panel, axis.clone())).or_insert_with(|| {
                let id = self.tree.add(panel, Role::Axis, batch);
                self.tree.nodes[id].axis = Some(axis.clone());
                id
            })
        } else if let Some(guide) = guide {
            *self.guides.entry((parent, guide)).or_insert_with(|| {
                let id = self.tree.add(parent, Role::Guide, batch);
                let node = &mut self.tree.nodes[id];
                match guide {
                    Guide::Section(section) => node.guide = Some(section),
                    Guide::Scale(scale) => {
                        node.layer = Some(scale.layer);
                        let mut address = crate::scales::ScaleRef::at(
                            node.panel.clone(),
                            scale.layer,
                            scale.channel,
                        );
                        if let Some(component) = scale.component {
                            address = address.component(component);
                        }
                        node.scale = Some(Arc::new(address));
                    }
                }
                id
            })
        } else {
            parent
        };
        let id = self.tree.add(parent, role, batch);
        self.tree.nodes[id].guide = self.tree.nodes[parent].guide;
        self.tree.nodes[id].scale = self.tree.nodes[parent].scale.clone();
        let node = &mut self.tree.nodes[id];
        node.axis = axis.cloned();
        node.read(text);
        if matches!(role, Role::Heading | Role::AxisTitle | Role::GuideTitle) {
            let label = node.label.clone();
            let target = &mut self.tree.nodes[parent];
            if target.label.is_none()
                && matches!(
                    (role, target.role),
                    (Role::Heading, Role::Figure | Role::Panel)
                        | (Role::AxisTitle, Role::Axis)
                        | (Role::GuideTitle, Role::Guide)
                )
            {
                target.label = label;
            }
        }
        id
    }
}

fn text_role(slot: Option<&Slot>) -> (Role, Option<&AxisRef>) {
    let role = match slot {
        Some(Slot::Decoration(role, _)) => match role {
            LayoutRole::Title => Role::Heading,
            LayoutRole::Subtitle => Role::Subtitle,
            LayoutRole::Caption => Role::Caption,
            LayoutRole::XLabel | LayoutRole::YLabel => Role::AxisTitle,
            _ => Role::Header,
        },
        Some(Slot::TextPanelTitle) => Role::Heading,
        Some(Slot::PanelAnnotation(_)) => Role::Annotation,
        Some(Slot::Axis(axis, which) | Slot::MatrixVariable(axis, which)) => {
            let role = match which {
                AxisText::Title => Role::AxisTitle,
                AxisText::Tick(_) | AxisText::MinorTick(_) => Role::Tick,
                _ => Role::Explanation,
            };
            return (role, Some(axis));
        }
        Some(Slot::Guide(_, which) | Slot::Scale(_, which)) => match which {
            GuideText::Label(GuideTextRole::Title, _) => Role::GuideTitle,
            GuideText::Label(..) | GuideText::Missing => Role::GuideEntry,
            _ => Role::Explanation,
        },
        Some(Slot::ValueExplanation) => Role::Explanation,
        _ => Role::Text,
    };
    (role, None)
}
