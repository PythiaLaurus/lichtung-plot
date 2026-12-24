//! Font-independent scientific domains and categorical axis sources.

pub(crate) mod positions;
pub(crate) mod prepared;
pub(crate) use prepared::{
    finish_facets, finish_panel, prepare_pair_axes, prepare_panel_axes, prepare_plot,
    prepare_plot_registration, prepare_registered, prepare_single_plot_panel,
};

#[cfg(test)]
thread_local! {
    pub(crate) static AXIS_PREPARATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
