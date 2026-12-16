//! Validated two-dimensional scientific source windows.

use super::time::AxisWindow;
use crate::{Error, Result};

/// Validated strictly ascending x/y scientific window in one coordinate space.
///
/// Each axis reuses the typed [`AxisWindow`] declaration: numeric bounds for
/// continuous numeric axes, or matched date/instant/duration bounds for the
/// corresponding temporal axis. The parent plot's actual projection decides
/// pixel placement; the window never retrains or expands its domain.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisWindow2D {
    pub(crate) x: AxisWindow,
    pub(crate) y: AxisWindow,
}

impl AxisWindow2D {
    /// Construct a two-dimensional window from two typed bound pairs.
    ///
    /// Either argument may be any pair accepted by [`AxisWindow`], such as
    /// `(10.0, 20.0)`, `(Date, Date)` or `(Timestamp, Timestamp)`.
    pub fn new<X, Y>(x: X, y: Y) -> Result<Self>
    where
        X: TryInto<AxisWindow>,
        X::Error: Into<Error>,
        Y: TryInto<AxisWindow>,
        Y::Error: Into<Error>,
    {
        Ok(Self {
            x: x.try_into().map_err(Into::into)?,
            y: y.try_into().map_err(Into::into)?,
        })
    }

    /// Construct from two pre-validated axis windows.
    #[must_use]
    pub const fn from_windows(x: AxisWindow, y: AxisWindow) -> Self {
        Self { x, y }
    }

    /// Borrow the validated horizontal window.
    #[must_use]
    pub const fn get_x(&self) -> &AxisWindow {
        &self.x
    }

    /// Borrow the validated vertical window.
    #[must_use]
    pub const fn get_y(&self) -> &AxisWindow {
        &self.y
    }
}
