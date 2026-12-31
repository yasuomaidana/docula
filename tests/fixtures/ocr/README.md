# OCR transcripts

One `.tsv` per picture, typed and checked by hand, one row per line of text: kind, `x0 y0 x1 y1` of the centre
line in pixels, text. Kind `=` is text, `*` is a key field that must be read exactly, and `?` is a line a person
cannot read reliably, which is left out of the character error rate.

`recibo-sintetico.png` is a drawn Mexican receipt (invented shop, the generic RFC `XAXX010101000`). It covers
Spanish accents; there is no photographed Mexican receipt in this repository. The other pictures are in the
parent directory.

`total-line.png` and `amount-due-line.png` are drawn lines with invented amounts, cut out of a page rendered at 150 dots per inch. They
have no transcript; the text is in the test.

Used by `crates/docula-ocr/tests/native/accuracy.rs`.
