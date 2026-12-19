//! Write a two-page PostScript document with an application-owned device.
//! Run `cargo run -p lichtung-plot --example mask_printer` in a writable directory.
mod printer;

use lichtung_plot::{
    coordinates::{DataClip, Transform2D},
    elements::Path2D,
    layout::SizeUnit,
    output::Pages,
    style::FillRule,
    Color, Element, Layer, Plot, Result,
};
use printer::MaskPrinter;

fn main() -> Result<()> {
    let ink = |path: Path2D| {
        // Only the sheet clip is needed; a panel clip is a separate drawing operation.
        Layer::new([Element::path(path)
            .transform(Transform2D::figure_px())
            .fill_paint(Color::rgb(0, 0, 0))
            .no_stroke()])
        .clip(DataClip::Visible)
    };
    let triangle = Path2D::from_points([(10., 20.), (30., 20.), (30., 40.)], true)?;
    let a = Plot::drawing().size(96, 96).add(ink(triangle)?)?;
    let frame = Path2D::rect(12., 12., 168., 72.)?
        .extend_path(&Path2D::rect(36., 30., 120., 36.)?)
        .fill_rule(FillRule::EvenOdd);
    let b = Plot::drawing()
        .size_with_unit(210., 297., SizeUnit::Millimeter)?
        .add(ink(frame)?)?;
    Pages::new(&[&a, &b])?.save_with("masks.ps", &mut MaskPrinter::new(720.))
}
