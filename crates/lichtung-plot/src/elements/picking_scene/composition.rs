//! Splice closed pick ranges at the same physical cuts as publication.
use super::{
    assign_op_orders, rect_to_krect, PickClipKind, PickGroup, PickImageSource, PickLeaf,
    PickLeafGeom, PickNode, PickScene, PickSceneBuilder, PickSceneInner,
};
use crate::composition::{FrozenBase, FrozenComposition, FrozenPlacement};
use crate::layout::fit::reserve_growth;
use crate::layout::Rect;
use crate::render::backend::Backend;
use crate::style::{BlendMode, Isolation};
use crate::{Error, Result};
use kurbo::Affine;
use std::sync::Arc;

type Position = (usize, usize);
const END: Position = (4, 0);

impl PickScene {
    fn into_parts(self) -> Result<PickSceneInner> {
        Arc::try_unwrap(self.inner)
            .map_err(|_| Error::Render("pick scene shared before frame completion".into()))
    }

    pub(crate) fn compose(
        plan: &FrozenComposition,
        base: Option<Self>,
        placements: &mut [(u32, Option<Self>)],
    ) -> Result<Self> {
        let first = plan.placements.len() - placements.len();
        let mut roots = Vec::new();
        let mut native = base.map(Self::into_parts).transpose()?;
        let mut cursor = (0, 0);
        let mut behind = 0;
        let origin = plan.origin();
        let translate = Affine::translate(origin);
        let mut source = native
            .as_mut()
            .map(|s| std::mem::take(&mut s.roots).into_iter());
        for placement in plan
            .ordered_placements()?
            .into_iter()
            .map(Some)
            .chain([None])
        {
            crate::operation::checkpoint()?;
            let cut = placement
                .and_then(|(_, p)| p.cut)
                .map_or(END, |c| (c.buffer, c.offset));
            if cut != cursor {
                if let (Some(native), Some(source)) = (&native, &mut source) {
                    let end = if cut == END {
                        behind + source.len()
                    } else {
                        native
                            .cuts
                            .binary_search_by_key(&cut, |(pos, _)| *pos)
                            .map(|i| native.cuts[i].1)
                            .map_err(|_| {
                                Error::Render("missing native pick paint boundary".into())
                            })?
                    };
                    let length = end
                        .checked_sub(behind)
                        .ok_or_else(|| Error::Render("unordered pick paint boundaries".into()))?;
                    let nodes =
                        crate::data::source::collect_source(source.by_ref().take(length).map(Ok))?;
                    append(
                        &mut roots,
                        nodes,
                        Some(plan.original),
                        translate,
                        0,
                        translate,
                    )?;
                    behind = end;
                } else if !roots.is_empty() {
                    // A sealed base owns no hits. Only the portions in front
                    // of an insertion can affect the new owners.
                    if let FrozenBase::Native(output) = &plan.base {
                        let bytes = output
                            .scene()
                            .native_outline_source()?
                            .closed_outline(output.scene().size(), cursor..cut)?;
                        let tree =
                            resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default())
                                .map_err(|error| {
                                    Error::Render(format!("sealed pick range: {error}").into())
                                })?;
                        let bounds = translate.transform_rect_bbox(rect_to_krect(plan.original));
                        reserve_growth(&mut roots, 1, "composition pick ranges")?;
                        roots.push(PickNode::Leaf(Box::new(PickLeaf {
                            op_order: 0,
                            owner: None,
                            bounds,
                            geom: PickLeafGeom::Image {
                                x: bounds.x0,
                                y: bounds.y0,
                                w: bounds.width(),
                                h: bounds.height(),
                                inv_transform: None,
                                source: PickImageSource::Sealed(Box::new(tree)),
                            },
                        })));
                    }
                }
                cursor = cut;
            }
            let Some((index, item)) = placement else {
                break;
            };
            let (offset, scene) = index.checked_sub(first).map_or((0, None), |i| {
                let (offset, scene) = &mut placements[i];
                (*offset, scene.take())
            });
            place(&mut roots, item, scene, offset, translate)?;
        }
        assign_op_orders(&mut roots)?;
        Ok(Self {
            inner: Arc::new(PickSceneInner {
                roots,
                cuts: Vec::new(),
            }),
        })
    }
}

fn place(
    roots: &mut Vec<PickNode>,
    item: &FrozenPlacement,
    scene: Option<PickScene>,
    offset: u32,
    translate: Affine,
) -> Result<()> {
    let content = &item.content;
    let clip = item
        .clip()
        .and_then(|r| r.intersection(content.frame))
        .and_then(|r| r.intersection(content.object));
    if content.is_empty() || (clip.is_none() && scene.is_none()) {
        return Ok(());
    }
    let (nodes, transform) = if let Some(scene) = scene {
        let output = content
            .native_output()
            .ok_or_else(|| Error::Render("placed pick scene lacks viewport".into()))?;
        let obj = content.object;
        let transform = Affine::new([
            obj.width() / output.width(),
            0.,
            0.,
            obj.height() / output.height(),
            obj.left(),
            obj.top(),
        ]);
        (scene.into_parts()?.roots, translate * transform)
    } else {
        let mut builder = PickSceneBuilder::new(None);
        builder.draw_fixed_content(content)?;
        (builder.body, translate)
    };
    append(roots, nodes, clip, transform, offset, translate)
}

fn append(
    roots: &mut Vec<PickNode>,
    children: Vec<PickNode>,
    clip: Option<Rect>,
    transform: Affine,
    offset: u32,
    translate: Affine,
) -> Result<()> {
    if children.is_empty() {
        return Ok(());
    }
    let mut group = PickGroup {
        opacity: 1.,
        blend: BlendMode::Normal,
        isolation: Isolation::Auto,
        clip: None,
        bounds: None,
        children,
    };
    if transform != Affine::IDENTITY || offset != 0 {
        group.place(transform, offset)?;
    }
    if let Some(clip) = clip {
        group.clip = Some(PickClipKind::Rect(
            translate.transform_rect_bbox(rect_to_krect(clip)),
        ));
    } else {
        // Keep original ink and ordinal even if this entire instance was
        // outside its accepted viewport. No point can see its contents.
        group.opacity = 0.;
    }
    group.finalize_bounds();
    reserve_growth(roots, 1, "composition pick ranges")?;
    roots.push(PickNode::Group(group));
    Ok(())
}
