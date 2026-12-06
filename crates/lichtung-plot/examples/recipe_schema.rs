//! Emit the JSON Schema of the current native recipe grammar.

fn main() {
    println!("{}", lichtung_plot::recipe::Recipe::schema());
}
