use super::*;

#[test]
fn fixed_and_mapped_alpha_guide_identity_preserves_distinct_coefficients(
) -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        guides::CanvasLegendPolicy,
        scales::{AlphaEncoding, AlphaValues},
    };
    let shared = |left, right| {
        Ok::<_, lichtung_plot::Error>(
            Canvas::grid(1, 2)?
                .panel(0, 0, left)?
                .panel(0, 1, right)?
                .legend_policy(CanvasLegendPolicy::Shared)
                .size(1500, 550),
        )
    };
    // Both coefficients round to byte 128. Fixed alpha belongs to the hue
    // glyph; mapped alpha has a separate declaration in the shared guide.
    let plot = context_plot().hue(CategoryValues::new("cohort", ["Control"; 2])?);
    let first = plot.clone().point_alpha(0.5)?;
    let second = plot.point_alpha(128. / 255.)?;
    let err = shared(&first, &second)?
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(err.contains("glyphs must match exactly"), "{err}");
    let svg = render_canvas(shared(&first, &first)?, "equal-fixed-alpha")?;
    assert_eq!(svg.matches("fill-opacity=\"0.5\"").count(), 5); // four points, one key

    let quality = CategoryValues::new("Quality", ["A"; 2])?;
    let mapped = |coefficient| {
        context_plot().point_alpha(AlphaEncoding::observations(AlphaValues::categorical(
            quality.clone(),
            |_| coefficient,
        )?))
    };
    let err = shared(&mapped(0.5)?, &mapped(128. / 255.)?)?
        .preflight()
        .unwrap_err()
        .to_string();
    assert!(err.contains("alpha declarations"), "{err}");
    Ok(())
}

fn context_plot() -> Plot<lichtung_plot::kind::Scatter> {
    Plot::scatter(
        NumericValues::new("x", [0., 1.]),
        NumericValues::new("y", [1., 2.]),
    )
}

#[test]
fn construction_defaults_are_captured_and_parent_theme_has_precedence() -> lichtung_plot::Result<()>
{
    use lichtung_plot::{theme::SurfaceTheme, Color};
    let paper = Theme::publication()
        .customize()
        .surfaces(SurfaceTheme::new(
            Color::rgb(222, 233, 244),
            Color::rgb(212, 223, 234),
        )?)
        .build()?;
    let child = Theme::nature().with_context(context_plot);
    // Native Canvas construction captures the active scope independently
    // of the child constructor and of the later render scope.
    let page = paper
        .with_context(|| Canvas::grid(1, 1))?
        .panel(0, 0, child)?;
    let svg = Theme::science().with_context(|| render_canvas(page, "captured-context"))?;
    assert!(svg.contains("#DEE9F4") && svg.contains("#D4DFEA"));
    Ok(())
}

#[test]
fn native_theme_scope_restores_on_unwind_and_is_thread_local() {
    let a = Theme::nature();
    let b = Theme::science();
    let barrier = std::sync::Barrier::new(2);
    let (left, right) = std::thread::scope(|scope| {
        let left = scope.spawn(|| {
            a.with_context(|| {
                barrier.wait();
                context_plot()
            })
        });
        let right = scope.spawn(|| {
            b.with_context(|| {
                barrier.wait();
                context_plot()
            })
        });
        (left.join().unwrap(), right.join().unwrap())
    });
    assert_eq!(left.get_default_theme(), Some(&a));
    assert_eq!(right.get_default_theme(), Some(&b));
    std::thread::scope(|scope| {
        let left = scope.spawn(|| left.render().unwrap());
        let right = scope.spawn(|| right.render().unwrap());
        left.join().unwrap();
        right.join().unwrap();
    });
    a.with_context(|| {
        let caught = std::panic::catch_unwind(|| b.with_context(|| panic!("scope unwind")));
        assert!(caught.is_err());
        assert_eq!(context_plot().get_default_theme(), Some(&a));
        assert!(std::thread::spawn(context_plot)
            .join()
            .unwrap()
            .get_default_theme()
            .is_none());
    });
    assert!(context_plot().get_default_theme().is_none());
}

#[test]
fn shared_legend_draws_one_explicit_frame_on_a_frameless_theme() -> lichtung_plot::Result<()> {
    use lichtung_plot::{
        guides::CanvasLegendPolicy,
        layout::RelativeSpacing,
        theme::{LegendFrameTheme, OutlineTheme},
        Color,
    };

    let publication = Theme::publication();
    assert!(publication.legend().get_frame().is_none());
    let frame = LegendFrameTheme::new(
        Color::rgb(231, 241, 251),
        Some(OutlineTheme::new(Color::rgb(13, 17, 19), 1.0)?),
        RelativeSpacing::ratio(2, 11)?,
    )?;
    let framed = publication
        .customize()
        .legend(publication.legend().clone().frame(Some(frame))?)
        .build()?;
    let plot = context_plot().hue(CategoryValues::new("treatment", ["Control", "Treated"])?);
    let page = Canvas::grid(1, 2)?
        .size(1600, 700)
        .panel(0, 0, &plot)?
        .panel(0, 1, plot)?
        .legend_policy(CanvasLegendPolicy::Shared)
        .theme(framed);
    let svg = render_canvas(page, "shared-frame")?;
    assert_eq!(svg.matches("fill=\"#E7F1FB\"").count(), 1);
    assert_eq!(svg.matches("stroke=\"#0D1113\"").count(), 1);
    Ok(())
}

#[test]
fn explicit_row_ids_address_original_nullable_members() -> lichtung_plot::Result<()> {
    use lichtung_plot::data::{DataRole, MemberAddress, SourceRows};
    let plot = Plot::scatter(
        NumericValues::new("x", [1., 2.]),
        NumericValues::nullable("y", [Some(1.), None]),
    )
    .source_rows(SourceRows::new([27, 91])?);
    let y = plot.data(DataRole::Y)?;
    let members = y.members(MemberAddress::RowId(91))?.unwrap();
    let entry = &members.entries()[0];
    let member = &entry.members().unwrap()[0];
    assert_eq!(member.address(), &MemberAddress::Slot(1));
    assert_eq!(member.row_id(), Some(91));
    assert!(entry.domain().components()[0].has_nulls());
    assert_eq!(entry.domain().source_rows().unwrap().as_slice(), &[27, 91]);
    Ok(())
}
