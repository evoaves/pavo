# Fonts of the tests

`PavoGallerySymbols.ttf` is a synthetic font with nine symbols, made by pavo-ui for its gallery and copied without a
change from `ui/crates/pavo-ui/examples/gallery_render/fonts`. It has no data of another font, and its licence is
the one of the repository, `MIT OR Apache-2.0`. The tests load it as "a font that is no font of the system". It has no
letters, so do not use it in an application.

## Fonts of the gallery pictures

`tests/showcase.rs` draws the pictures of `docs/gallery/` with these fonts, Be Vietnam Pro Regular of the gallery of
pavo-ui, and the symbols above, so that a picture does not depend on the fonts of a machine. The two files are
unchanged copies of the ones in https://github.com/google/fonts (`ofl/`), under the SIL Open Font License 1.1.

| File | Font | Licence |
|---|---|---|
| `BeVietnamPro-SemiBold.ttf` | Be Vietnam Pro SemiBold | `OFL-BeVietnamPro.txt` |
| `DMMono-Regular.ttf` | DM Mono Regular | `OFL-DMMono.txt` |
