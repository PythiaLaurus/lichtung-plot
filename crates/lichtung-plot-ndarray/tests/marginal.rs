use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use lichtung_plot_ndarray::{data::PanelData, AdapterError, Marginal, PanelDraw, Plot};
use ndarray::{array, s};

#[test]
fn joint_pairs_the_reversed_logical_rows_with_their_attached_values() -> Result<(), AdapterError> {
    static CALLED: AtomicBool = AtomicBool::new(false);
    let data = array![
        [1., 10., 100.],
        [2., f64::NAN, 200.],
        [3., 30., 300.],
        [4., 40., 400.]
    ];
    let draw = PanelDraw::function(|s: &PanelData| {
        let w = s.numeric("w")?;
        assert_eq!(s.slots(), &[0, 1, 3]);
        assert_eq!(
            w.iter().collect::<Vec<_>>(),
            [Some(400.), Some(300.), Some(100.)]
        );
        assert_eq!(w.source_slot(2), Some(3));
        CALLED.store(true, Relaxed);
        Ok(Plot::scatter(s.x()?, s.y()?))
    })
    .numeric("w", 2usize);
    Marginal::from_data(data.slice(s![..;-1,..]), 0usize, 1usize)?.joint(draw)?;
    assert!(CALLED.load(Relaxed));
    Ok(())
}
