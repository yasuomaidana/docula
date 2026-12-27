# Photos of real receipts

There are none yet (DOCULA-75). All scenes of the segmenter are drawn, so nobody knows how often it is right on a
photo. `tests/photo_tests.rs` reads every photo in this folder that has a count beside it, and passes without photos.

## What to put here

For each photo two files with the same name: `name.jpg` (or `.jpeg`, `.png`) and `name.json`:

```json
{ "documents": 3, "joined": null }
```

`documents` is the number of documents the segmenter should return, counted by a person. `joined` is `null`, or
`"no_legible_text"` or `"narrow_margin"` if one document is expected to be reported as receipts that may be joined.

## Which photos

Taken with a phone, as it comes from the camera (JPEG, 8 megapixels or more, not cropped, not edited), 24 in all:

| Receipts lie on | Table | Photos |
|---|---|---|
| a dark folder, mat or tray, a finger's width apart | plain and bright; wood; stone; patterned cloth | 2 each, with 2 and with 4 receipts |
| the same, with thermal receipts that have faded or are out of focus | wood; stone; patterned cloth | 2 each |
| a dark mat that is hardly larger than the receipts (1 to 2 mm seen around them) | plain and bright; wood | 2 each |
| a dark table, without a mat | dark wood or plain | 2 |
| nothing: one invoice or form with a ruled table, a dark head or panel, a framed paragraph | plain and dark; plain and bright | 2 each |

Half of them in daylight, half under a lamp in the evening. At least one long till receipt (longer than 1:6).

## No personal data

Only receipts of the owner, and none with a name, an address, a card or account number, a tax id of a person, a
loyalty number or a signature on it. Cover such a part with a strip of paper before the photo is taken; a black bar
drawn afterwards changes what the segmenter sees. Remove the location and the device from the metadata
(`exiftool -all= name.jpg`).
