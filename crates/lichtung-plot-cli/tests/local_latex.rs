use lichtung_plot::{
    errors::{BudgetResource, DiagnosticKind, OperationPhase},
    Error, Text, TextRun,
};
use lichtung_plot_cli::{LocalLatex, LocalLatexError};

#[test]
#[ignore = "requires local Tectonic 0.15.0 with cached LaTeX and Ghostscript 10"]
fn one_box_preserves_detached_white_ink_and_pen() -> Result<(), Box<dyn std::error::Error>> {
    let tex = LocalLatex::default().preamble(r"\newcount\seen");
    let formula = tex.math(
        r"\global\advance\seen by 1\ifnum\seen>1\errmessage{second typesetting}\fi
          \smash{\rlap{\kern-100bp\special{color push rgb 1 1 1}%
          \vrule width 4bp height 7bp depth 3bp\special{color pop}}}
          \hbox{\vrule width 5bp height 2bp depth 1bp\kern6bp}",
        10. * 96. / 72.27,
    )?;
    let bp = 96. / 72.;
    // TeX rounds input lengths to scaled points.
    assert!((formula.advance() - 11. * bp).abs() < 0.001);
    assert!((formula.ascent() - 2. * bp).abs() < 0.001);
    assert!((formula.descent() - bp).abs() < 0.001);
    let metrics = Text::runs(vec![TextRun::formula(formula)]).measure()?;
    let ink = metrics.ink_bounds().unwrap();
    let pen = metrics.logical_bounds().left();
    let baseline = metrics.first_baseline().unwrap();
    // One sample at the original 720 dpi, including edge antialiasing.
    let sample = 96. / 720.;
    assert!((ink.left() - pen + 100. * bp).abs() <= sample);
    assert!((ink.top() - baseline + 7. * bp).abs() <= sample);
    assert!((ink.left() + ink.width() - pen - 5. * bp).abs() <= sample);
    assert!((ink.top() + ink.height() - baseline - 3. * bp).abs() <= sample);
    Ok(())
}

#[test]
#[ignore = "requires local Tectonic 0.15.0 with cached LaTeX and Ghostscript 10"]
fn oversized_crop_reports_the_producers_pixel_limit_before_rasterization() {
    // Half-bp edges round out to 421 x 422 bp, plus a 1 bp guard on each side.
    let result = LocalLatex::default().math(
        r"\hbox{\kern.5bp\vrule width420bp height420.5bp depth.5bp}",
        16.,
    );
    let Err(LocalLatexError::Core(Error::Render(diagnostic))) = result else {
        panic!("expected a formula raster preparation failure");
    };
    assert_eq!(
        diagnostic.context().operation(),
        Some(OperationPhase::Prepare)
    );
    assert_eq!(
        diagnostic.kind(),
        &DiagnosticKind::BudgetExceeded {
            resource: BudgetResource::Pixels,
            required: 4230 * 4240,
            limit: 16_777_216,
        }
    );
}

#[test]
#[ignore = "requires local Tectonic 0.15.0 with cached LaTeX"]
fn a_skipped_macro_special_invalidates_even_a_successful_pdf() {
    let error = LocalLatex::default()
        .preamble(r"\def\markit{\special{dvisvgm:raw <path/>}}")
        .math(r"x\markit", 16.)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("special") && error.contains("dvisvgm"),
        "{error}"
    );
}
