//! Prepared direct-panel alignment constraint graph construction.

use super::{
    alignment_count_add_left, alignment_filled, alignment_sequence, alignment_vec, AlignmentBox,
    AlignmentClassCollection, AlignmentEdges, DeclaredAlignmentBinding,
    PreparedAlignmentConstraints, PreparedAlignmentPanel, PreparedCenterGroup,
    PreparedCenterSolveComponent, PreparedCenterSubcomponent,
};
use crate::Error;

#[expect(
    clippy::too_many_lines,
    reason = "one deterministic pass builds left, right and center constraint classes with exact fallible reservations"
)]
pub(super) fn prepare_alignment_axis(
    groups: &[DeclaredAlignmentBinding],
    horizontal: bool,
    target: AlignmentBox,
    placements: &super::super::placement::Placements,
) -> Result<PreparedAlignmentConstraints, Error> {
    let mut total = 0usize;
    for group in groups {
        crate::operation::check()?;
        if group.indices.len() < 2 {
            return Err(Error::Data(
                "Canvas alignment requires at least two panels".into(),
            ));
        }
        total = total
            .checked_add(group.indices.len())
            .ok_or_else(|| Error::Render("Canvas alignment member count overflowed".into()))?;
    }
    let mut unique = alignment_vec(total, "Canvas alignment members")?;
    for group in groups {
        for &index in &group.indices {
            crate::operation::check()?;
            unique.push(index);
        }
    }
    let key = |&index: &usize| super::member_key(placements, index);
    unique.sort_unstable_by_key(key);
    unique.dedup();
    let count = unique.len();
    let mut left_parent = alignment_vec(count, "Canvas alignment left classes")?;
    crate::operation::check()?;
    left_parent.extend(0..count);
    let mut right_parent = alignment_vec(count, "Canvas alignment right classes")?;
    crate::operation::check()?;
    right_parent.extend(0..count);
    let mut center_parent = alignment_vec(count, "Canvas alignment center classes")?;
    crate::operation::check()?;
    center_parent.extend(0..count);
    let mut center_used = alignment_vec(count, "Canvas alignment center flags")?;
    center_used.resize(count, false);
    let baseline_count = if groups.iter().any(|g| g.edges == AlignmentEdges::Baseline) {
        count
    } else {
        0
    };
    let mut baseline_parent = alignment_sequence(baseline_count, "Canvas baseline classes")?;
    let mut baseline_used = alignment_filled(baseline_count, false, "Canvas baseline members")?;
    for group in groups {
        crate::operation::check()?;
        let first = group.indices[0];
        let first_position = unique
            .binary_search_by_key(&key(&first), key)
            .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
        for &member in &group.indices {
            crate::operation::check()?;
            let member_position = unique
                .binary_search_by_key(&key(&member), key)
                .map_err(|_| Error::Render("Canvas alignment member disappeared".into()))?;
            let align_low = match group.edges {
                AlignmentEdges::Both => true,
                AlignmentEdges::Start => horizontal,
                AlignmentEdges::End => !horizontal,
                AlignmentEdges::Center | AlignmentEdges::Baseline => false,
            };
            let align_high = match group.edges {
                AlignmentEdges::Both => true,
                AlignmentEdges::Start => !horizontal,
                AlignmentEdges::End => horizontal,
                AlignmentEdges::Center | AlignmentEdges::Baseline => false,
            };
            if align_low {
                union_alignment_positions(&mut left_parent, first_position, member_position);
            }
            if align_high {
                union_alignment_positions(&mut right_parent, first_position, member_position);
            }
            if group.edges == AlignmentEdges::Baseline {
                baseline_used[member_position] = true;
                union_alignment_positions(&mut baseline_parent, first_position, member_position);
            }
            if group.edges == AlignmentEdges::Center {
                center_used[member_position] = true;
                union_alignment_positions(&mut center_parent, first_position, member_position);
            }
        }
    }
    let left_classes =
        collect_alignment_classes(&mut left_parent, None, "Canvas alignment left classes")?;
    let right_classes =
        collect_alignment_classes(&mut right_parent, None, "Canvas alignment right classes")?;
    let center_input = collect_alignment_classes(
        &mut center_parent,
        Some(&center_used),
        "Canvas alignment center classes",
    )?;
    let baselines = collect_alignment_classes(
        &mut baseline_parent,
        Some(&baseline_used),
        "Canvas baseline members",
    )?
    .members;
    let mut panels = alignment_vec(count, "Canvas alignment panels")?;
    for (position, &index) in unique.iter().enumerate() {
        crate::operation::check()?;
        let left = left_classes.of_position[position]
            .ok_or_else(|| Error::Render("Canvas alignment left class disappeared".into()))?;
        let right = right_classes.of_position[position]
            .ok_or_else(|| Error::Render("Canvas alignment right class disappeared".into()))?;
        panels.push(PreparedAlignmentPanel {
            index,
            left,
            right,
            center: None,
        });
    }
    let left_count = left_classes.members.len();
    let right_count = right_classes.members.len();
    let (center_groups, center_components) = prepare_center_groups(
        &mut panels,
        left_count,
        right_count,
        center_input.members,
        &baselines,
    )?;
    Ok(PreparedAlignmentConstraints {
        target,
        horizontal,
        panels,
        left_classes: left_classes.members,
        right_classes: right_classes.members,
        baselines,
        center_groups,
        center_components,
    })
}
#[expect(
    clippy::too_many_lines,
    reason = "one deterministic graph pass merges shared center pairs, builds equality subcomponents and partitions joint solve components"
)]
fn prepare_center_groups(
    panels: &mut [PreparedAlignmentPanel],
    left_count: usize,
    right_count: usize,
    center_members: Vec<Vec<usize>>,
    baselines: &[Vec<usize>],
) -> Result<(Vec<PreparedCenterGroup>, Vec<PreparedCenterSolveComponent>), Error> {
    if center_members.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut prelim_pairs =
        alignment_vec(center_members.len(), "Canvas alignment center pair sets")?;
    let mut prelim_members =
        alignment_vec(center_members.len(), "Canvas alignment center member sets")?;
    let mut total_pairs = 0usize;
    let mut total_members = 0usize;
    for members in center_members {
        crate::operation::check()?;
        let mut pairs = alignment_vec(members.len(), "Canvas alignment center pairs")?;
        for &member in &members {
            let panel = &panels[member];
            pairs.push((panel.left, panel.right));
        }
        pairs.sort_unstable();
        pairs.dedup();
        if pairs.len() < 2 {
            continue;
        }
        total_pairs = total_pairs
            .checked_add(pairs.len())
            .ok_or_else(|| Error::Render("Canvas alignment center pair count overflowed".into()))?;
        total_members = total_members.checked_add(members.len()).ok_or_else(|| {
            Error::Render("Canvas alignment center member count overflowed".into())
        })?;
        prelim_pairs.push(pairs);
        prelim_members.push(members);
    }
    let prelim_count = prelim_pairs.len();
    if prelim_count == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut class_parent = alignment_sequence(prelim_count, "Canvas alignment center class merge")?;
    let mut incidences = alignment_vec(total_pairs, "Canvas alignment center pair incidence")?;
    for (class, pairs) in prelim_pairs.iter().enumerate() {
        for &(left, right) in pairs {
            incidences.push((left, right, class));
        }
    }
    incidences.sort_unstable();
    for pair in incidences.windows(2) {
        crate::operation::check()?;
        if pair[0].0 == pair[1].0 && pair[0].1 == pair[1].1 {
            union_alignment_positions(&mut class_parent, pair[0].2, pair[1].2);
        }
    }
    let mut root_group = alignment_filled(
        prelim_count,
        usize::MAX,
        "Canvas alignment center group roots",
    )?;
    let mut groups = alignment_vec(prelim_count, "Canvas alignment center groups")?;
    let mut class_group = alignment_vec(prelim_count, "Canvas alignment center class mapping")?;
    for class in 0..prelim_count {
        crate::operation::check()?;
        let root = find_root(&mut class_parent, class);
        if root_group[root] == usize::MAX {
            root_group[root] = groups.len();
            groups.push(PreparedCenterGroup {
                pairs: Vec::new(),
                target_members: Vec::new(),
                members: Vec::new(),
                subcomponents: Vec::new(),
            });
        }
        class_group.push(root_group[root]);
    }
    let mut member_counts =
        alignment_filled(groups.len(), 0usize, "Canvas alignment group counts")?;
    for class in 0..prelim_count {
        crate::operation::check()?;
        let group = class_group[class];
        member_counts[group] = member_counts[group]
            .checked_add(prelim_members[class].len())
            .ok_or_else(|| {
                Error::Render("Canvas alignment group member count overflowed".into())
            })?;
    }
    for group in 0..groups.len() {
        crate::operation::check()?;
        groups[group].members =
            alignment_vec(member_counts[group], "Canvas alignment center member lists")?;
    }
    for class in 0..prelim_count {
        crate::operation::check()?;
        let group = class_group[class];
        for &member in &prelim_members[class] {
            groups[group].members.push(member);
        }
    }
    let mut memberships = alignment_vec(total_members, "Canvas alignment center pair memberships")?;
    for (group, value) in groups.iter_mut().enumerate() {
        crate::operation::check()?;
        value.members.sort_unstable();
        value.members.dedup();
        for &position in &value.members {
            let panel = &panels[position];
            memberships.push((group, panel.left, panel.right, position));
        }
    }
    memberships.sort_unstable();
    let mut pair_counts = alignment_filled(groups.len(), 0usize, "Canvas alignment pair counts")?;
    let mut previous = None;
    for &(group, left, right, _) in &memberships {
        crate::operation::check()?;
        let key = (group, left, right);
        if previous != Some(key) {
            pair_counts[group] = pair_counts[group]
                .checked_add(1)
                .ok_or_else(|| Error::Render("Canvas alignment pair count overflowed".into()))?;
            previous = Some(key);
        }
    }
    for group in 0..groups.len() {
        groups[group].pairs = alignment_vec(pair_counts[group], "Canvas alignment center pairs")?;
        groups[group].target_members =
            alignment_vec(pair_counts[group], "Canvas alignment center target members")?;
    }
    previous = None;
    for &(group, left, right, position) in &memberships {
        crate::operation::check()?;
        let key = (group, left, right);
        if previous != Some(key) {
            groups[group].pairs.push((left, right));
            groups[group].target_members.push(position);
            previous = Some(key);
        }
    }
    for (group, value) in groups.iter().enumerate() {
        crate::operation::check()?;
        for &position in &value.members {
            panels[position].center = Some(group);
        }
    }
    let mut node_buffer = Vec::new();
    let mut parent_buffer = Vec::new();
    for value in &mut groups {
        crate::operation::check()?;
        let node_upper =
            value.pairs.len().checked_mul(2).ok_or_else(|| {
                Error::Render("Canvas alignment subcomponent node overflowed".into())
            })?;
        node_buffer.clear();
        crate::layout::fit::reserve(
            &mut node_buffer,
            node_upper,
            "Canvas alignment subcomponent nodes",
        )?;
        for &(left, right) in &value.pairs {
            crate::operation::check()?;
            let right_node = alignment_count_add_left(
                left_count,
                right,
                "Canvas alignment right node overflowed",
            )?;
            node_buffer.push(left);
            node_buffer.push(right_node);
        }
        node_buffer.sort_unstable();
        node_buffer.dedup();
        let node_count = node_buffer.len();
        parent_buffer.clear();
        crate::layout::fit::reserve(
            &mut parent_buffer,
            node_count,
            "Canvas alignment subcomponent parents",
        )?;
        parent_buffer.extend(0..node_count);
        for &(left, right) in &value.pairs {
            crate::operation::check()?;
            let left_position = node_buffer
                .binary_search(&left)
                .map_err(|_| Error::Render("Canvas alignment left node disappeared".into()))?;
            let right_node = alignment_count_add_left(
                left_count,
                right,
                "Canvas alignment right node overflowed",
            )?;
            let right_position = node_buffer
                .binary_search(&right_node)
                .map_err(|_| Error::Render("Canvas alignment right node disappeared".into()))?;
            union_alignment_positions(&mut parent_buffer, left_position, right_position);
        }
        let mut root_subcomponent = alignment_filled(
            node_count,
            usize::MAX,
            "Canvas alignment subcomponent roots",
        )?;
        let mut subcomponent_count = 0usize;
        for local in 0..node_count {
            if local % 128 == 0 {
                crate::operation::check()?;
            }
            let root = find_root(&mut parent_buffer, local);
            if root == local {
                root_subcomponent[root] = subcomponent_count;
                subcomponent_count = subcomponent_count.checked_add(1).ok_or_else(|| {
                    Error::Render("Canvas alignment subcomponent count overflowed".into())
                })?;
            }
        }
        let mut left_counts = alignment_filled(
            subcomponent_count,
            0usize,
            "Canvas alignment subcomponent left counts",
        )?;
        let mut right_counts = alignment_filled(
            subcomponent_count,
            0usize,
            "Canvas alignment subcomponent right counts",
        )?;
        for local in 0..node_count {
            crate::operation::check()?;
            let subcomponent = root_subcomponent[find_root(&mut parent_buffer, local)];
            let node = node_buffer[local];
            let counts = if node < left_count {
                &mut left_counts
            } else {
                &mut right_counts
            };
            counts[subcomponent] = counts[subcomponent].checked_add(1).ok_or_else(|| {
                Error::Render("Canvas alignment subcomponent count overflowed".into())
            })?;
        }
        let mut subcomponents =
            alignment_vec(subcomponent_count, "Canvas alignment subcomponents")?;
        for subcomponent in 0..subcomponent_count {
            crate::operation::check()?;
            subcomponents.push(PreparedCenterSubcomponent {
                left_classes: alignment_vec(
                    left_counts[subcomponent],
                    "Canvas alignment subcomponent left classes",
                )?,
                right_classes: alignment_vec(
                    right_counts[subcomponent],
                    "Canvas alignment subcomponent right classes",
                )?,
            });
        }
        for local in 0..node_count {
            crate::operation::check()?;
            let subcomponent = root_subcomponent[find_root(&mut parent_buffer, local)];
            let node = node_buffer[local];
            if node < left_count {
                subcomponents[subcomponent].left_classes.push(node);
            } else {
                subcomponents[subcomponent]
                    .right_classes
                    .push(node - left_count);
            }
        }
        value.subcomponents = subcomponents;
    }
    let total_vars = left_count
        .checked_add(right_count)
        .ok_or_else(|| Error::Render("Canvas alignment variable count overflowed".into()))?;
    let total_nodes = total_vars
        .checked_add(groups.len())
        .ok_or_else(|| Error::Render("Canvas alignment component node overflowed".into()))?;
    let mut solve_parent = alignment_sequence(total_nodes, "Canvas alignment solve components")?;
    for panel in panels.iter() {
        crate::operation::check()?;
        let right_node = alignment_count_add_left(
            left_count,
            panel.right,
            "Canvas alignment right node overflowed",
        )?;
        union_alignment_positions(&mut solve_parent, panel.left, right_node);
    }
    for (group_index, value) in groups.iter().enumerate() {
        let marker = total_vars
            .checked_add(group_index)
            .ok_or_else(|| Error::Render("Canvas alignment group marker overflowed".into()))?;
        for &(left, right) in &value.pairs {
            crate::operation::check()?;
            let right_node = alignment_count_add_left(
                left_count,
                right,
                "Canvas alignment right node overflowed",
            )?;
            union_alignment_positions(&mut solve_parent, marker, left);
            union_alignment_positions(&mut solve_parent, marker, right_node);
        }
    }
    // Baselines tie the motion of CSS top classes, but distinct measured
    // offsets still give distinct endpoints in center equations.
    let mut links = Vec::new();
    for group in baselines {
        let first = panels[group[0]].right;
        for &member in &group[1..] {
            crate::operation::check()?;
            let other = panels[member].right;
            if first != other {
                union_alignment_positions(
                    &mut solve_parent,
                    left_count + first,
                    left_count + other,
                );
                crate::layout::fit::reserve_growth(&mut links, 1, "Canvas baseline links")?;
                links.push((first, other));
            }
        }
    }
    let mut root_component = alignment_filled(
        total_nodes,
        usize::MAX,
        "Canvas alignment solve component roots",
    )?;
    let mut components = alignment_vec(groups.len(), "Canvas alignment solve components")?;
    for group_index in 0..groups.len() {
        crate::operation::check()?;
        let marker = total_vars
            .checked_add(group_index)
            .ok_or_else(|| Error::Render("Canvas alignment group marker overflowed".into()))?;
        let root = find_root(&mut solve_parent, marker);
        let component = if root_component[root] == usize::MAX {
            let index = components.len();
            root_component[root] = index;
            components.push(PreparedCenterSolveComponent {
                left_classes: Vec::new(),
                right_classes: Vec::new(),
                group_indices: Vec::new(),
                baseline_links: Vec::new(),
                panels: Vec::new(),
            });
            index
        } else {
            root_component[root]
        };
        let groups_list = &mut components[component].group_indices;
        crate::layout::fit::reserve_growth(groups_list, 1, "Canvas alignment component groups")?;
        groups_list.push(group_index);
    }
    for (first, other) in links {
        let root = find_root(&mut solve_parent, left_count + first);
        if let Some(component) = components.get_mut(root_component[root]) {
            let links = &mut component.baseline_links;
            crate::layout::fit::reserve_growth(links, 1, "Canvas baseline component links")?;
            links.push((first, other));
        }
    }
    for node in 0..total_vars {
        crate::operation::check()?;
        let root = find_root(&mut solve_parent, node);
        let component = root_component[root];
        if component == usize::MAX {
            continue;
        }
        let list = if node < left_count {
            &mut components[component].left_classes
        } else {
            &mut components[component].right_classes
        };
        crate::layout::fit::reserve_growth(list, 1, "Canvas alignment component classes")?;
        list.push(if node < left_count {
            node
        } else {
            node - left_count
        });
    }
    for (position, panel) in panels.iter().enumerate() {
        crate::operation::check()?;
        let root = find_root(&mut solve_parent, panel.left);
        let component = root_component[root];
        if component != usize::MAX {
            let list = &mut components[component].panels;
            crate::layout::fit::reserve_growth(list, 1, "Canvas alignment component panels")?;
            list.push(position);
        }
    }
    Ok((groups, components))
}

fn collect_alignment_classes(
    parent: &mut [usize],
    active: Option<&[bool]>,
    owner: &str,
) -> Result<AlignmentClassCollection, Error> {
    let len = parent.len();
    let mut root_class = Vec::new();
    crate::layout::fit::reserve(&mut root_class, len, owner)?;
    root_class.resize(len, usize::MAX);
    let mut class_count = 0usize;
    for position in 0..len {
        crate::operation::check()?;
        if active.is_some_and(|flags| !flags[position]) {
            continue;
        }
        let root = find_root(parent, position);
        if root == position {
            root_class[root] = class_count;
            class_count = class_count
                .checked_add(1)
                .ok_or_else(|| Error::Render(format!("{owner} count overflowed").into()))?;
        }
    }
    let mut counts = Vec::new();
    crate::layout::fit::reserve(&mut counts, class_count, owner)?;
    counts.resize(class_count, 0usize);
    let mut class_of = Vec::new();
    crate::layout::fit::reserve(&mut class_of, len, owner)?;
    class_of.resize(len, None);
    for position in 0..len {
        crate::operation::check()?;
        if active.is_some_and(|flags| !flags[position]) {
            continue;
        }
        let root = find_root(parent, position);
        let class = root_class[root];
        if class == usize::MAX {
            return Err(Error::Render(format!("{owner} root disappeared").into()));
        }
        counts[class] = counts[class]
            .checked_add(1)
            .ok_or_else(|| Error::Render(format!("{owner} member count overflowed").into()))?;
        class_of[position] = Some(class);
    }
    let mut classes = Vec::new();
    crate::layout::fit::reserve(&mut classes, class_count, owner)?;
    for &count in &counts {
        crate::operation::check()?;
        let mut members = Vec::new();
        crate::layout::fit::reserve(&mut members, count, owner)?;
        classes.push(members);
    }
    for (position, class) in class_of.iter().copied().enumerate() {
        crate::operation::check()?;
        let Some(class) = class else {
            continue;
        };
        classes[class].push(position);
    }
    Ok(AlignmentClassCollection {
        members: classes,
        of_position: class_of,
    })
}

fn union_alignment_positions(parent: &mut [usize], a: usize, b: usize) {
    let a = find_root(parent, a);
    let b = find_root(parent, b);
    if a != b {
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        parent[high] = low;
    }
}

fn find_root(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        parent[node] = parent[parent[node]];
        node = parent[node];
    }
    node
}
