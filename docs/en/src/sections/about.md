<a id="about"></a>
## About this guide

[简体中文](../zh-CN/index.html#about)

`lichtung-plot` is a standalone scientific renderer available for Rust and
Python. It owns display data snapshots, validation, display statistics, text
layout and publication of images, multi-page documents and animations.
Applications decide the scientific analysis and supply inferential results,
estimates and intervals. The renderer has no network access, does not download
fonts or data, and does not choose hypothesis tests.

This page combines the gallery and the guide. The [gallery](#gallery) links each
figure directly to a walkthrough on this page. After the first figure and the
data basics, the sections cover [plot families](#families), the [ndarray](#ndarray)
and [Polars](#polars) adapters, the [Python interface](#python), measurements
and [axes](#axes), [themes](#themes), [text and annotations](#text),
[facets and Canvas](#composition), and [output files](#output). Use the
contents menu at the top to jump to any section.

The walkthroughs use synthetic or explicitly supplied example data; each figure
states that boundary and explains which inputs to replace. Code excerpts come
from the linked executable examples. Run the complete linked source rather than
copying an excerpt alone: Rust examples may import the helper modules under
`examples/support/`, and Python examples use the installed package. The
[last section](#build-docs) gives the dependencies, commands and output
locations for running complete examples.

For exact public signatures, see the [Rust API documentation](https://docs.rs/lichtung-plot)
or the [Python reference](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md)
and the type hints shipped with the package. This guide focuses on tasks,
complete examples and the usage limits that affect results.
