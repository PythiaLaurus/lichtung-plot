use lichtung_plot_polars::{
    data::{DataPayload, DataRole, RawKey},
    recipe::RecipeFigure,
    Matrix,
};
use polars_core::prelude::df;

#[test]
fn matrix_pairs_keep_named_x_and_rediscover_y_after_reordering() {
    let frame = df!("A" => [1.,2.], "B" => [3.,4.]).unwrap();
    let plot = Matrix::pairs_from_data(&frame, ["B", "A"], ..).unwrap();
    let recipe = plot.get_recipe().unwrap();
    let next = df!("B" => [7.,8.], "C" => [9.,10.], "A" => [Some(11.),None]).unwrap();
    let RecipeFigure::Matrix(rebuilt) = recipe.build_with([("data", &next)]).unwrap() else {
        panic!("matrix")
    };
    let data = rebuilt.data(DataRole::Variables).unwrap();
    let DataPayload::Variables(vars) = data.value() else {
        panic!("matrix variables")
    };
    let xs = vars.x_variables();
    let ys = vars.y_variables().collect::<Vec<_>>();
    assert_eq!(xs.len(), 2);
    assert_eq!(xs[1].key, RawKey::from("A"));
    assert_eq!(ys.len(), 3);
    assert_eq!(ys[1].key, RawKey::from("C"));
    assert_eq!(ys[2].values.get(1), Some(None));
    assert_eq!(xs[1].values.get_source(), ys[2].values.get_source());
}
