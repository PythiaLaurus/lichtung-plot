"""Construction defaults follow the caller's Python context, not rendering."""

from contextlib import contextmanager
from contextvars import ContextVar
from typing import Iterator

from ._native import Theme

_current: ContextVar[Theme | None] = ContextVar("lichtung_plot_default_theme", default=None)


def current() -> Theme | None:
    return _current.get()


@contextmanager
def context(theme: Theme) -> Iterator[None]:
    token = _current.set(theme)
    try:
        yield
    finally:
        _current.reset(token)
