//! PyO3 methods expanded before its single impl is parsed.

macro_rules! plot_api {
    (
        text { $($text:ident, $get_text:ident : $text_cap:ident =>
            $clear_style:ident, $clear_layout:ident;)* }
        clear { $($clear:ident : $clear_cap:ident;)* }
        layout { $($layout:ident : $layout_cap:ident;)* }
        format { $($format:ident : $format_cap:ident => $slot:ident;)* }
        generation { $($generation:ident, $get_generation:ident : $generation_cap:ident => $tick_slot:ident;)* }
        flag { $($flag:ident : $flag_cap:ident;)* }
        manual { $($manual:item)* }
    ) => {
        impl NativePlot {
            $(
                pub(super) fn $get_generation(&self) -> Option<core::coordinates::AxisTickPolicy> {
                    numeric_kinds!($generation_cap, read_generation, self, $get_generation)
                }
            )*
        }

        #[pymethods]
        impl PyPlotOwner {
            $(
                fn $get_text(&self) -> PyResult<Option<values::PyText>> {
                    let native = native_snapshot(self.native.as_ref())?;
                    read_text!($text_cap, native.as_ref(), $get_text)
                }

                fn $text(
                    slf: &Bound<'_, Self>,
                    text: &Bound<'_, PyAny>,
                    style: &Bound<'_, PyAny>,
                    layout: &Bound<'_, PyAny>,
                    unset: &Bound<'_, PyAny>,
                ) -> PyResult<()> {
                    let intent = values::text_intent(text, style, layout, unset)?;
                    Self::update(slf, |native| {
                        map_capability!($text_cap, native, plot => {
                            let mut plot = plot.$text(intent.native);
                            if intent.clear_style {
                                plot = plot.$clear_style();
                            }
                            if intent.clear_layout {
                                plot = plot.$clear_layout();
                            }
                            plot
                        })
                    })
                }
            )*
            $(
                fn $clear(slf: &Bound<'_, Self>) -> PyResult<()> {
                    Self::update(slf, |native| {
                        map_capability!($clear_cap, native, plot => plot.$clear())
                    })
                }
            )*
            $(
                fn $layout(
                    slf: &Bound<'_, Self>,
                    layout: PyRef<'_, PyTextLayout>,
                ) -> PyResult<()> {
                    let native_layout = layout.native.clone();
                    drop(layout);
                    Self::update(slf, |native| {
                        map_capability!($layout_cap, native, plot => plot.$layout(native_layout))
                    })
                }
            )*
            $(
                #[pyo3(signature = (format))]
                fn $format(
                    slf: &Bound<'_, Self>,
                    format: Option<PyRef<'_, PyNumericFormat>>,
                ) -> PyResult<()> {
                    let (native_format, roots) = match format {
                        Some(format) => {
                            let (native, roots) = format.snapshot(slf.py())?;
                            (Some(native), roots)
                        }
                        None => (None, Vec::new()),
                    };
                    Self::update_callback(slf, CallbackSlot::$slot, roots, |native| {
                        map_capability!($format_cap, native, plot => plot.$format(native_format))
                    })
                }
            )*
            $(
                fn $get_generation(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
                    let native = native_snapshot(self.native.as_ref())?;
                    let policy = native.$get_generation().ok_or_else(|| {
                        PyTypeError::new_err("this exact plot family does not support that operation")
                    })?;
                    let roots = callbacks::clone_roots(py, self.roots.for_slot(&CallbackSlot::$tick_slot))?;
                    match policy {
                        core::coordinates::AxisTickPolicy::Numeric(ticks) =>
                            Ok(Py::new(py, PyTickGeneration::from_parts(ticks, roots))?.into_any()),
                        core::coordinates::AxisTickPolicy::Time(ticks) =>
                            Ok(Py::new(py, PyTimeTicks::from_parts(ticks, roots))?.into_any()),
                    }
                }

                fn $generation(
                    slf: &Bound<'_, Self>,
                    generation: &Bound<'_, PyAny>,
                ) -> PyResult<()> {
                    let (native_generation, roots) =
                        if let Ok(policy) = generation.extract::<PyRef<'_, PyTickGeneration>>() {
                            let (native, roots) = policy.snapshot(slf.py())?;
                            (core::coordinates::AxisTickPolicy::from(native), roots)
                        } else if let Ok(policy) = generation.extract::<PyRef<'_, PyTimeTicks>>() {
                            let (native, roots) = policy.snapshot(slf.py())?;
                            (core::coordinates::AxisTickPolicy::from(native), roots)
                        } else {
                            return Err(PyTypeError::new_err(
                                "tick generation policy must be TickGeneration or TimeTicks",
                            ));
                        };
                    Self::update_callback(slf, CallbackSlot::$tick_slot, roots, |native| {
                        map_capability!($generation_cap, native, plot =>
                            plot.$generation(native_generation))
                    })
                }
            )*
            $(
                fn $flag(slf: &Bound<'_, Self>, visible: bool) -> PyResult<()> {
                    Self::update(slf, |native| {
                        map_capability!($flag_cap, native, plot => plot.$flag(visible))
                    })
                }
            )*
            $($manual)*
        }
    };
}
