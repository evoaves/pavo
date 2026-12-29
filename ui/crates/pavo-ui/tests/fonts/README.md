# Test fonts

| File | Source | Licence |
|---|---|---|
| `PavoTestSvgRefused.ttf` | Synthetic, no upstream font data; byte-identical copy of `engine/crates/pavo-engine/tests/fonts/PavoTestSvgRefused.ttf` (built there by `synth_color_fonts.py`). U+E000 is a glyph with only an `SVG ` document that holds a text element, which the engine does not draw | MIT OR Apache-2.0 (the repository's) |

Used by `tests/diagnostics.rs` only; the `pavo-ui` library does not load it.
