use super::*;
use crate::{
    composition::{compose, ImageAsset},
    layout::{PanelPath, SizeUnit},
    operation::{self, CancelToken, OperationOptions},
    output::PixelOptions,
    Output, Plot, Theme,
};

fn frame(width: u32, content: &str) -> Result<Output> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="80">{content}</svg>"#
    );
    Ok(compose(ImageAsset::from_svg_bytes(svg.as_bytes())?, [])?
        .output()
        .clone())
}

#[test]
fn tight_preserves_motion_and_ignores_ink_inside_a_clip_hole() -> Result<()> {
    let left = frame(100, r#"<rect x="10" y="20" width="10" height="10"/>"#)?;
    let right = frame(100, r#"<rect x="80" y="20" width="10" height="10"/>"#)?;
    let empty = frame(
        100,
        r#"
        <defs><clipPath id="hole" clip-rule="evenodd">
          <path d="M0 0H100V80H0Z M10 10H90V70H10Z"/>
        </clipPath></defs>
        <g clip-path="url(#hole)"><rect x="40" y="50" width="10" height="10"/></g>"#,
    )?;
    let frames = [&empty, &left, &right, &empty];
    let tight = ExportRegion::tight();
    let common = tight.for_frames(&frames)?;
    let plan = common.resolve(left.scene())?;
    assert_eq!(plan.selected, Rect::new(10., 20., 80., 10.)?);
    assert_eq!(plan.padding.map(f64::to_bits), [9.6_f64.to_bits(); 4]);

    let pad = Insets::zero()
        .left(Length::px(2.)?)
        .right(Length::px(3.)?)
        .top(Length::px(1.)?)
        .bottom(Length::px(4.)?);
    let common = tight.clone().pad(pad).for_frames(&frames)?;
    for (output, start) in [(&left, 2), (&right, 72)] {
        let pixels = output.pixels_with_options(PixelOptions::default().region(common.clone()))?;
        assert_eq!((pixels.width(), pixels.height()), (85, 15));
        let row = &pixels.as_bytes()[85 * 4..2 * 85 * 4];
        let painted = row
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(x, pixel)| (pixel[3] > 0).then_some(x))
            .collect::<Vec<_>>();
        assert_eq!(painted, (start..start + 10).collect::<Vec<_>>());
    }

    let middle = frame(100, r#"<rect x="45" y="4" width="10" height="10"/>"#)?;
    let with_middle = tight.for_frames(&[&left, &middle, &right])?;
    assert_eq!(
        with_middle.resolve(right.scene())?.selected,
        Rect::new(10., 4., 80., 26.)?
    );
    assert_eq!(with_middle, tight.for_frames(&[&right, &middle, &left])?);
    Ok(())
}

#[test]
fn all_empty_falls_back_to_exact_common_viewport_even_within_a_search_clip() -> Result<()> {
    let blank = Plot::drawing()
        .size_with_unit(769., 144., SizeUnit::Point)?
        .render()?;
    let clip = Rect::new(2., 2., 10., 10.)?;
    let tight = ExportRegion::tight()
        .within(clip)
        .pad(Insets::all(Length::px(4.)?));
    assert_eq!(tight.resolve(blank.scene())?.selected, clip);
    let common = tight.for_frames(&[&blank, &blank])?;
    let plan = common.resolve(blank.scene())?;
    assert_eq!(plan.selected, blank.scene().viewport()?);
    assert_eq!(
        plan.size.raster_dimensions(PngSizing::Dpi(180.))?,
        (1938, 375)
    );
    assert_eq!(plan.size.point_dimensions()?, (775., 150.));

    // The rounded CSS widths agree, but the inch value lies below the DPI tie.
    let other = Plot::drawing()
        .size_with_unit(769. / 72., 2., SizeUnit::Inch)?
        .render()?;
    assert_eq!(blank.scene().viewport()?, other.scene().viewport()?);
    assert!(tight.for_frames(&[&blank, &other]).is_err());
    Ok(())
}

#[test]
fn unknown_ink_reports_its_frame_and_explicit_sampling_can_retry() -> Result<()> {
    let left = frame(100, r#"<rect x="10" y="20" width="10" height="10"/>"#)?;
    let blur = frame(
        100,
        r#"
        <defs><filter id="blur"><feGaussianBlur stdDeviation="2"/></filter></defs>
        <rect x="70" y="20" width="10" height="10" filter="url(#blur)"/>"#,
    )?;
    let tight = ExportRegion::tight().pad(Insets::zero());
    let err = tight.for_frames(&[&left, &blur]).unwrap_err();
    assert!(err.to_string().contains("frame 2"), "{err}");
    let sampled = tight.pixel_coverage(PngSizing::Scale(2.));
    let expected = sampled
        .resolve(left.scene())?
        .selected
        .union(sampled.resolve(blur.scene())?.selected);
    let common = sampled.for_frames(&[&left, &blur])?;
    assert_eq!(common.resolve(left.scene())?.selected, expected);
    assert!(expected.width() > 70. && expected.width() < 90.);
    Ok(())
}

#[test]
fn only_an_absolute_screen_can_span_different_viewports_and_keeps_both_clips() -> Result<()> {
    let small = frame(60, "")?;
    let large = frame(100, "")?;
    let frames = [&small, &large];
    for region in [
        ExportRegion::full(),
        ExportRegion::tight(),
        ExportRegion::rect(RectRef::viewport()),
    ] {
        let err = region.for_frames(&frames).unwrap_err();
        assert!(err.to_string().contains("frame 2"), "{err}");
    }
    let rect = Rect::new(50., -4., 60., 24.)?;
    let common = ExportRegion::rect(rect).for_frames(&frames)?;
    let a = common.resolve(small.scene())?.point_frame()?;
    let b = common.resolve(large.scene())?.point_frame()?;
    assert_eq!(a.css_to_pt.map(f64::to_bits), b.css_to_pt.map(f64::to_bits));
    assert_eq!(a.clip_css_px, Some(Rect::new(50., 0., 10., 20.)?));
    assert_eq!(b.clip_css_px, Some(Rect::new(50., 0., 50., 20.)?));
    Ok(())
}

#[test]
fn an_equal_size_cannot_hide_a_moving_reference_or_padding_origin() -> Result<()> {
    let drawing = |padding| {
        let base = Theme::publication();
        let composition = base.composition().clone().root_padding(padding)?;
        Plot::drawing()
            .size(200, 100)
            .theme(base.customize().composition(composition).build()?)
            .render()
    };
    let a = drawing(Insets::zero().left(Length::px(8.)?))?;
    let b = drawing(Insets::zero().right(Length::px(8.)?))?;
    let area = ExportRegion::rect(RectRef::plot_area(PanelPath::root()));
    assert!(area.for_frames(&[&a, &b]).is_err());
    assert!(ExportRegion::full()
        .pad_layout()
        .for_frames(&[&a, &b])
        .is_err());
    let common = area.pad_layout().for_frames(&[&a, &a])?;
    assert_eq!(
        common.resolve(a.scene())?.selected,
        Rect::new(8., 0., 192., 100.)?
    );
    Ok(())
}

#[test]
fn empty_input_and_cancellation_do_not_produce_a_partial_region() -> Result<()> {
    let full = ExportRegion::full();
    assert!(full.for_frames(&[]).is_err());
    let out = frame(100, "")?;
    let token = CancelToken::new();
    let options = OperationOptions::default().cancellation(token.clone());
    let result = operation::run(&options, || {
        token.cancel();
        full.for_frames(&[&out, &out])
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    assert!(full.for_frames(&[&out, &out]).is_ok());
    Ok(())
}
