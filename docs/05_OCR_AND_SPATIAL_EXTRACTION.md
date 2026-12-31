# Module 03: Multi-Lingual OCR & Spatial Extraction

## 1. Overview & Purpose

The **Multi-Lingual OCR & Spatial Extraction** module is the text recognition core of Step 1. It receives normalized image tensors, detects text polygon boundaries across complex layouts (dense invoice tables, multi-column bank statements), and recognizes character sequences in Latin and CJK scripts.

Key operational requirements:
1. **Multi-Lingual Coverage:** Latin and CJK scripts in one model pass, without choosing a language. Only Latin script is tested here.
2. **Dense Tabular Detection:** Accurately delineate micro-fonts in line-item tables adjacent to large header titles.
3. **Spatial Preservation:** Maintain exact 2D bounding boxes $(x_0, y_0, x_1, y_1)$ to preserve spatial layout (e.g. proximity of "Total Due" to "$1,250.00").

```mermaid
flowchart TD
    PreImg[Page Image] --> DBNet[1. Text Detection: PP-OCRv6 small]
    
    DBNet --> BBoxes[Rotated Rectangles & Unclip]
    BBoxes --> CropSort[Crop Text Regions & Top-to-Bottom / Left-to-Right Sort]
    
    CropSort --> CRNN[2. Text Recognition: PP-OCRv6 small]
    
    CRNN --> Recognized[Recognized Text Tokens + Confidence Scores]
    Recognized --> SpatialMap[Spatial Layout Reconstruction & Serialization]
```

---

## 2. Engine

The native engine (`docula-ocr`, feature `native-ocr`) runs the official PP-OCRv6 small ONNX models on
[`rten`](https://github.com/robertknight/rten), a runtime written in Rust. The pipeline around the two networks
is in `crates/docula-ocr/src/native`.

**What is free of C and C++.** The normal and build dependencies of the engine alone, on every platform:

```sh
cargo tree -p docula-ocr --no-default-features --features native-ocr --edges normal,build --target all
```

They contain no C or C++ code, no bindings and no prebuilt libraries. `scripts/check-ocr-native-rust.sh` enforces exactly
this in CI: by crate name, by the `links` key, and by searching the packages for foreign source and library files. In a
package without a build script the search leaves out `tests`, `examples`, `benches` and packages nested outside `src`,
unless a source of the package names a file there. Cargo does not compile them for a dependency; the git checkout of
`oxipix` has C++ programs there that make its reference data.
It does not hold for anything larger. The same command without the feature flags, or for another crate, shows:

| What is built | In the tree | Where it comes from |
|---|---|---|
| `docula-ocr` with default features | `cc` | `region-detector` -> `docula-preprocess` -> `pdf_oxide` -> `chrono` -> `iana-time-zone` -> `iana-time-zone-haiku`. Only a build for the Haiku operating system uses it. `docula` and `docula-cli` have it too, through `chrono` |
| `docula`, `docula-cli` | `cc`, on every platform | build dependency of `blake3`, through `embedag` and `docula-rag`. `embedag` sets blake3's feature `pure`, with which it compiles no C |
| | `libsqlite3-sys`, `pq-sys` | bindings to the C libraries SQLite and libpq, through `diesel` and `docula-hitl` |
| | `cc`, in WebAssembly builds | `sqlite-wasm-rs`, through `diesel` |

Bindings to the operating system (`windows-sys`, `core-foundation-sys`, `linux-raw-sys`) are not counted here.

`DbNetDetector` (Otsu threshold and connected components, feature `region-detector`) only finds regions and reads
nothing. A pipeline without an engine fails with `OcrError::NotConfigured` on a page that needs OCR.

### 2.1 Why this one

Compared on 2026-12-26 on five fixtures with hand-checked transcripts (character error rate, CER; key fields read
exactly), with prototypes:

| Candidate | CER | Fields | Verdict |
|---|---|---|---|
| `rten` 0.28 and PP-OCRv6 small, pipeline here | 5.19 % | 76/95 | chosen |
| `rusto-core` 0.4.1, same models | 6.92 % | 72/95 | its own inference runtime was a few weeks old; its confidences separate right from wrong lines less well |
| `ocrs` 0.14.0 | 11.64 % | 44/95 | the alphabet has no accented letters, the API has no confidences, and the weights are CC-BY-SA-4.0 |
| `tract-onnx` 0.23.12, `pure-onnx-ocr` 0.3.2 | not run | | `cc` in the build tree |
| `ffai-carmenta` 0.14.2 | not run | | `aws-lc-sys`, `cmake` and `cc` in the tree |
| `ocr` 0.1.6 | not run | | `cc` in the tree |
| `pagesift-ocr` 1.8.1 | not run | | made for PDF pages; two months old |

Other model sizes on the same pipeline: tiny 5.82 % (67/95 fields), medium 6.87 % (77/95) at 139 MB instead of 31 MB.

### 2.2 Models

| File | Source and revision | SHA-256 |
|---|---|---|
| `ppocrv6-small-det.onnx` | huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx @ `28fe5895c24fd108c19eb3e8479f4ab385fbfc62` | `d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e` |
| `ppocrv6-small-rec.onnx` | huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx @ `b8f84f0b80c529de40b4fbb3544b84fa7233a513` | `5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634` |
| `ppocrv6-small-rec.yml` | same as above | `ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1` |

**Licence and attribution.** PP-OCRv6 small text detection and recognition models by the PaddleOCR authors
(PaddlePaddle), <https://github.com/PaddlePaddle/PaddleOCR>, Apache License 2.0, used unmodified. Whoever ships the
files with a product has to include a copy of that licence and keep this notice (`ModelStore::ATTRIBUTION`).

The files are neither in git nor in a package. `docula ocr-models download`, or a call of `ModelStore::download`,
fetches them and installs a file only when its SHA-256 matches; every load checks it again. Loading or running the
engine, `docula extract` included, never downloads: missing models are an error.

The download runs the system's `curl`. `ring` and `aws-lc-rs`, the usual TLS providers of Rust HTTP clients, contain C;
`rustls-rustcrypto` is a pre-release; `graviola` needs no C compiler but calls itself very new and supports only
`x86_64` and `aarch64` processors with certain features. The SHA-256 decides whether a file is accepted, so the client
is not trusted with that. A connection that is not made within 30 seconds, or that stalls for a minute, is retried three
times and then given up. Windows 10 and later and macOS come with `curl`; small Linux images often do not, and then
the command fails with a message and installs nothing. `ModelStore::download_with` takes another HTTP client. The directory is `[ocr] model_dir` (`ModelStore::from_config`), else `$DOCULA_OCR_MODELS`,
else `docula/ocr` in the user's cache directory. Without a network, copy the files there under the names above.

---

## 3. Detailed Architecture & Mechanisms

### 3.1 From pixels to lines

1. **Detection.** The page is scaled so that its short side has at least 736 and its long side at most 2560 pixels
   (`with_max_detection_side`). The network gives a text probability per pixel; connected regions become rotated
   rectangles (`Quad`), widened to the full glyph height.
   A small picture is enlarged by no more than 1.5 times, because the network does not see letters that are too large (DOCULA-88):
   a strip with "Amount due: EUR 512.86" grew more than five times and gave no text at all. One whose short side is below 300 pixels grows by
   no more than 1.25 times: of 60 drawn strips with one line of 14 to 32 points, 14 gave no text then, 28 with 1.5. Images whose short side has 491 pixels
   or more are scaled as before. Of 600 drawn lines in 160 small pictures (letters of 10 to 40 pixels, one to eight lines), 516 were
   read right and with confidence with 1.5 for all, 328 before.
2. **Recognition.** Each rectangle is cut from the original pixels, turned level, scaled to a height of 48 pixels and
   read. Regions much taller than wide are also tried as a line on its side, running up or down.
   The network reads "$3" with a raised "50" as "$350", with a confidence of 1.00. So the heights of neighbouring digits are
   measured in the picture (`native/sizes.rs`, on the connected components of `oxipix`). Where they change, each part is read
   on its own and becomes a line of its own, with the printed gap between the boxes; section 3.4 joins them or keeps them
   apart. If the parts do not give the same characters again, or it is unclear where one ends, the confidence is 0. So it
   is for an amount without a printed separator whose digits differ in any other way.
3. **Confidence.** `OcrLine::confidence` is that of the *weakest glyph*. The usual mean hides one wrong digit in a
   long line; it is available as `mean_confidence`. In a pipeline a line below `min_token_confidence` (0.85) sends the
   document to a person, see [docs/13](13_HUMAN_IN_THE_LOOP_AND_ACTIVE_LEARNING.md) section 3.1.
4. **Tilt.** `OcrPage::level_spans()` returns the lines as if the page were level, which grouping into rows needs:
   on a page tilted by a few degrees a price can be a whole row higher than its item.

### 3.2 Accuracy

Measured on 2026-12-30 on an Apple computer with `crates/docula-ocr/tests/native/accuracy.rs`; CI repeats it and fails when a value gets
worse than the limits set there, which allow two or three more wrong characters. The transcripts are in
`tests/fixtures/ocr`. Rows a person cannot read have no error rate; the last column counts the characters the engine
reported on them, which nobody can check.

| Fixture | CER | Key fields | Characters on unreadable rows |
|---|---|---|---|
| `receipt.png`, photograph, German | 0.00 % | 15/15 | 0 |
| `receipt-v2.png`, crumpled and tilted, English | 1.69 % | 16/16 | 0 |
| `receipt-v3.png`, badly damaged, Dutch | 20.50 % | 11/22 | 26 |
| `invoice_example.png`, digital, English | 0.20 % | 22/22 | 9 |
| `application.png`, form filled in by hand, English | 6.52 % | 14/20 | 0 |
| `ocr/recibo-sintetico.png`, drawn, Spanish | 0.21 % | 37/37 | 0 |

`receipt`, `invoice_example` and `recibo-sintetico` turned either way: at most 1.24 % at 8 and 20 degrees, and 2.48 % at 30
and 40 degrees.

A line counts as right when it holds whole words of its row and no word beside it is missing: "2,50" is wrong for "12,50".
At a confidence of 0.85, on the first five pictures:

| Lines | Pass | Sent to a person |
|---|---|---|
| Wrong (23) | 3: "312 EK Rotterdam", "6,01", "0.00" | 20 |
| Right (155) | 137 | 18 |
| On unreadable rows (7) | 1: "Aari" | 6 |

Known limits:

- Lines of small pictures can be missed without a mark. Of the 154 drawn pictures with a short side below 491 pixels, 14 had a line that
  was missing or wrong and nothing with a low confidence, 103 before the enlargement was limited.
- The alphabet has `¿`, `ñ` and accented vowels but no `¡`, which is read as `i`; the confidence does not show it.
- A page may be tilted by up to about 40 degrees. Closer to 45, short words and single characters can be read sideways.
  A page lying on its side or upside down is not turned upright.
- On crumpled or curled paper `level_spans()` can leave a column up to a row off, so names and prices do not line up.
- The sizes of digits are measured only when each digit is ink of its own. An amount whose digits touch each other goes to a
  person if a currency stands before it. Cents that are hardly smaller than the amount (more than 0.78 of its height) and on
  the same line are read as one number.
- In fonts with old-style figures (Georgia, Hoefler Text) the digits of every number have several heights. There most prices with
  raised cents go to a person. Plain prices with a printed separator do not, but rows with a whole number ("750 ml", "2500") do
  more often: 40 of 189 drawn rows in Georgia, Georgia Bold and Hoefler Text, against 5 of 126 in six other fonts. Fonts with thin
  strokes (Big Caslon, Bodoni, Didot, Athelas) are marked more often too.
- Raised cents are more often marked than read when the print is blurred or small. These drawn prices, with raised cents of
  0.45 to 0.75 of the size, were read before the rule on whole amounts below was added. The pictures were not used to set the
  limits; other prices in the fonts of the last three rows were:

  | Raised cents | Fonts | Prices | Right | To a person | Wrong, not marked |
  |---|---|---|---|---|---|
  | "$" in front | 7 | 105 | 66 | 37 | 2 |
  | "$" in front | 9 | 135 | 51 | 83 | 1 |
  | No currency | the same 9 | 135 | 66 | 64 | 5 |
  | "€" behind | the same 9 | 135 | 71 | 64 | 0 |

  Five of the 8 wrong ones are 100 times the amount ("890" for 8,90), 4 of them in fonts with old-style figures. In the other
  3 the cents or the whole price are missing. In 17 fonts that were never used for tuning, 19 of 1071 raised prices (about 2 %)
  were wrong and not marked, also before that rule: 8 of 357 with "€" behind, 11 of 357 without a currency, none with "$" in
  front. Compare the totals.
- The pictures of that table also hold two prices with printed cents, and a price without a currency is joined only beside such a
  column (section 3.4). A receipt where every price has raised cents and no currency is not read: of 357 such prices none is
  right and 346 go to a person.
- On a page where at least two other rows have small cents, or digits whose sizes are not clear, an amount without printed cents at
  the end of a row gets confidence 0. It can be "8" and a small "90" read as "890". This rule catches 24 of the 26 wrong prices that
  were known (the 19 above among them); the row of the other two shows no price. It costs a look at every real whole amount on
  such a page, and also on a page without small cents if its font (Skia, Georgia Italic) or blurred print makes two amounts
  unclear. A page with one such row, or none, is not touched, and neither is the text layer of a PDF file.
- Without a currency beside it, a number is not taken for such an amount if it starts with "0" and has more than 3 digits, has
  more than 7 digits, is a date with points, ends with "%", has "*" in front, is a single digit, or starts with a letter that
  does not look like a digit. So a folio or postcode with a leading zero, a phone number with more than 7 digits, and a
  count of one digit change nothing. Limits: "Mesa 12", "Articulo 30417", a year, a phone number of 7 digits ("481 9034"), a
  number without a leading zero ("100482") and a code that begins with S or B ("S20417") look like amounts, and send the page
  to a person when the number stands apart from its name. A single digit without a currency whose raised cents were lost is
  not marked.
- A quantity close to a smaller price can be read as one number: "49.78" for 4 and 9.78 on noisy print, but also "18570.97" for 18
  and 570.97 on clean print in Bodoni. Of 105 drawn rows in 7 fonts 2 are wrong and not marked, of 119 rows in 17 other fonts 10.
- Digits on creased paper can look like two sizes, and then a line that is read right goes to a person.
- Faint print can be missed entirely, and then no confidence tells. Compare the totals (`reconcile`, below).
- A wrong character can still have a high confidence. Amounts need the arithmetic check too.
- A pipeline reads the first page only. A document with more pages, slides or workbook sheets goes to review, also a
  TIFF with several pages and an animated PNG, GIF or WebP. The second picture inside a JPEG (MPO) is not looked for.
- On a PDF page with a text layer, OCR reads only the pictures. If it has invisible characters (`3 Tr`) and the page has a picture, it is
  a scan with a text layer of unknown quality and goes to review. The same holds for text painted under the picture. A scan
  with a little visible text on it (a stamp, a fax header, a signature) is read by OCR. A receipt
  pasted into a digital report is read too, or goes to review; what is left out of logos and small pictures is in `docs/03`,
  section 3.2.
- A region that looks like text but gives no visible character is not in `OcrPage::lines`. `extract_spans`, which the
  pipeline uses, returns it as U+FFFD with confidence 0, so the document goes to review; specks under 2 pixels do not.
- Whatever sets a confidence to 0 says why in `SpatialSpan::doubt` (`OcrLine::doubt` for the native engine), and the reason for
  review quotes it. A low score of the network has no cause.

  | `docula_core::Doubt` | Set by |
  |---|---|
  | `SmallCents` | the native engine: digits of two sizes in a line that it cannot separate |
  | `CentsElsewhere` | the native engine: an amount without cents on a page with small ones |
  | `SplitAmount` | `join_split_amounts` (section 3.4), and the native engine for a quantity beside a smaller price |
  | `UncertainSpacing` | the text layer of a PDF file: digits that can be one number or several |
  | `UnreadableText` | the text layer and the readers of office files: a code without a character, or content that cannot be followed |
  | `UnreadableRegion` | the native engine: a region without a visible character |
  | `NoConfidence` | a score that is NaN or not between 0 and 1 |
  | `Sideways` | `parse_receipt`, for a number in a text on its side; the confidence stays as it is |
  | `AmountInParts` | the text layer: "12." and "50" with a blank between them that nobody wrote |
  | `DisputedValue` | a form field or note whose value in the file is not what the page shows, or cannot be compared with it |
  | `MarkedForRemoval` | an annotation of the kind `StrikeOut` or `Redact`; the text is still on the page and is read |
  | `Comment` | the `/Contents` of a mark, a stamp or a comment |
  | `HiddenText` | a form field or note whose appearance has invisible text |
  | `OneMedium` | a form field or note that is only on the screen or only on paper |
  | `OtherTextThere` | a form field or note where the page has other text |
  | `NotInPicture` | a form field or note that the rendered page lacks, beside the text that OCR reads |
  | `UnreadPicture` | the readers of office files: a picture, chart or drawing (`docs/19`, section 3.4) |
  | `UnreadPart` | the readers of office files: a header, footer, note, comment or change (`docs/19`, section 3.4) |
  | `Unknown` | nobody: a cause that a newer version stored is loaded as this one |

  More causes can come later (`#[non_exhaustive]`). A stored span without the field loads as before.
- **One cause per line.** A span keeps the first cause that was set. The review names one part of a line, the one with the lowest
  confidence and among equals the first that has a cause. `Printed::doubt` is the first cause in the row from the left. So
  a line with two doubtful amounts names one of them, and the reviewer has to check the whole line.
- There is no photographed Mexican receipt among the fixtures. The CER below 5 % that DOC-1202 asks for on those is
  not shown; the only Mexican one is drawn.

### 3.3 Line items without a model

`docula_domains::parse_receipt` (feature `line-items`, DOC-1207) turns `level_spans()` into items (description,
quantity, unit price, amount), subtotal, taxes, total, folio and date. Amounts are fixed-point integers
(`fair_split::Scaled`), never floating point. A row that fits no rule comes back in `unparsed` with a reason. When a rule
could either read more or be wrong, it reads less:

- **A row with a readable amount** is unparsed when a digit, a sign or a bracket beside the amount or at the edge of its
  label is not understood (`$ 1 234.50`, `- 5.00`, `-EUR 5,00`, `-TOTAL | 5.00`). Amounts need exactly two decimals, and
  groups of digits are not joined. Labels of a total are known phrases (`TOTAL A PAGAR`, `IMPORTE TOTAL`, `TOTAL M.N.`).
- **A row without a readable amount, outside the items,** is unparsed when it holds a digit, or a sign or a currency beside a
  cell, unless each number is recognised. There is no list of damaged forms. Recognised are:
  - by their form: date, time (with a label, a date, seconds or "pm"), phone, tax number, web or mail address, tax rate, a
    period of days, amount in words;
  - behind a label: the number of a receipt, shop, till, table, pump, customer, waiter, server or authorisation, the
    number of guests or articles; also a bar code. The label counts only at the start of the row, or directly behind
    something recognised or a word such as "No." (`Ticket: 004512 Caja: 05`). In `Consumo mesa | 450` the number may be
    the amount. Exceptions: a label with `#` in a column of its own (`BILL TO | INVOICE # | US-001`), and
    `Bar | Tisch 7`;
  - an address: a street, a postcode, or a quarter directly behind the number. Without "No." that number needs three digits
    (`EDISON 1235 NTE`), so `Queso 45 Centro` goes to a person, but `Queso 450 Centro` cannot be told from an address;
  - the ending of a card, beside the name of a card or in groups (`XXXX XXXX XXXX 1234`), when every other word of the
    row belongs to a card payment.

  On a row that names money (`Mesa 45 | Total`, `Flete 150 Centro`) neither a label nor an address explains a number; only
  the count in `TOTAL ARTICULOS 3` does. The price is that unknown footers with a number (`Unidad 4`,
  `Server: Dana | Table 12`) go to a person.
- **A name that ends in a number** (`Refresco 600 | 18.00`) is an item only when the items make the total, whatever else
  is unknown on the receipt.
- **Quantities** need a times sign (`2 x Pan`) or a unit price that multiplies to the amount within half a cent.
  Otherwise the number stays in the description ("7 Up", "2X4 Madera"). A name above its price line
  (`Coca Cola` / `2 x 15.50  31.00`) is joined when a quantity other than one proves the product.
- **The line directly above the first item** is returned as unparsed, because it may be the start of a long name, unless it
  is a table heading, has a date, a time or a receipt number, or the item starts with its own quantity other than one, multiplies
  out and the receipt balances. A receipt without a heading is therefore often reviewed.
  The rule for unknown numbers holds for that line in every case.
- **`reconcile()`** compares the sums to the cent. `Balanced` also needs that no unparsed row may show an amount, and that
  every tax is added to the items or proven to be included: by the subtotal, by the printed rate on the whole total, or
  by the printed base and rate (`IVA 16% | 100.00 | 16.00`) when only a part of the items is taxed. Otherwise the result is
  `TaxNotProven`. A row of a tax table is taken for a repeated tax only when it names the same tax, or none and exactly
  one tax has its rate and amount. Rows with `NoAmount` do not change the result, but `needs_review` reports them.

- **Amounts in two sizes and text on its side** are treated as in section 3.4, also when the spans do not come from the pipeline.
  A doubtful amount is unparsed as `UnclearAmount`, and so is a text on its side that holds a number; it belongs to no row.
  `Printed::doubt` of every row says why the engine or the layout doubts it, and is empty when only the numbers do not fit.
  A receipt with such a text is never `Balanced`. `spans` of a printed value still name the places in the caller's list.

`needs_review(min_confidence)` combines all of this with the confidence of the amounts.

**Remaining risk.** On curled or tilted paper the price column can be off by a row, and a name is paired with a
neighbouring price *even when the sums balance*. A price without a name withdraws every item whose own quantity, other
than one, does not prove the pair (this happens on `receipt-v2.png` and `receipt-v3.png`, whose items all go to a
person). When the rows at both ends were lost as well, or two prices changed places, nothing shows it. Do not present
items from such a page as certain unless a quantity other than one, printed in front of the name on the same line, multiplies
out. An item printed on two lines is not confirmed that way: its quantity stands with the price, and the line above can
even be one of the header (`Tienda La Esquina` / `2 x 15.50  31.00`).

Also unnoticed, because the numbers fit together: the same misreading in an item and the total (`10,000` cut to `10,00` in
both); a wrong payment or change; a tax with a label damaged beyond recognition and no rate, which becomes an item; a line
above the first item wrongly taken for a header, so that a part of a name or an item without a price is missing; a quantity
without a printed unit price (`3 x Pan  15.00`); a lost price written like something harmless (`7:00` after a date) or
behind a label that starts its row or follows something recognised (`Orden | 120`, `14/03/2026 Mesa 450`; also `Check | 45`,
which in the US may be a payment); a card payment with filler stars that lost its point (`Tarjeta | ****1250`); an article or
a discount outside the items of which only words were read; a price inside a name (`Pan 0.90 Leche | 20.00`); a minus read as
another character (`_Pan | 5.00`); a discount without its minus or a tip outside the total; and a tax and its base both
misread so that the rate still fits.

**Several photos of one receipt.** `level_spans()` numbers every picture as page 0. Set `page_index` of each photo's spans to
its place in the order before joining them. Stitch overlapping photos first: repeated rows are all counted, because
two equal rows can be two purchases.

### 3.4 Spatial Layout Reconstruction (`SpatialLayoutMap`)

To feed spatial data into Step 2 (LLMs) effectively, raw bounding boxes are converted into a layout-preserving, 2D-aligned representation:

1. **Amounts in two sizes** (`docula_core::join_split_amounts`). Price tags and receipts print cents small, raised, lowered or
   under a line, and each part is a span. Parts that touch (at most 0.18 of the smaller font size apart; a blank has 0.25 or
   more) become one amount when
   - the separator is printed where they meet ("12" and a small ".50"), or
   - there are exactly two small digits behind a whole number, and a currency stands before them, or behind raised ones, or at
     least two prices with printed cents end at the same place in other rows. "$1" and "99" become "$1.99". The separator is
     a comma if all other prices on the page have one, or if there are none and "€" stands behind the amount.

   Otherwise both parts get confidence 0 and the document goes to a person: a footnote mark behind an amount, an exponent
   ("10" with a raised "12"), a time with raised minutes, a price without a currency or a column, a number within a sentence.
   So do two raised digits behind a whole amount when another whole amount ends at the same place in another row. Units ("m²")
   and ordinals ("1st") are no amounts and stay as they are.

   Digits behind a blank are never joined: "2 12.50" is a quantity and a price, also when the price is smaller. If the separator
   stands beside that blank ("12" and a raised ".50"), both parts are marked. Two small or
   raised digits without a separator ("$3 50") are marked there, up to 0.7 of the font size apart; all else is two numbers.
   **Remaining risk:** a footnote mark of two digits behind the only whole amount of its column ("$25" with a raised "12") looks
   exactly like cents and is read as "$25.12". **Always marked:** raised cents before "kr" or "zł" without a price column,
   prices with three decimals, amounts in brackets or with the minus behind.
2. **Text on its side** (`docula_core::find_sideways`), turned by 90 or 270 degrees beside upright rows, is taken out of the rows and
   becomes a line of its own, placed by its top. It is found by the shape of its box compared with the other boxes of the page: as
   narrow and as high as upright text would be when turned. Texts of one or two
   characters and other angles are not found. On a page that is turned as a whole nothing counts as on its side.
   On a digital page (`SpatialLayoutMap::from_digital_page`) large letters beside several rows, such as "SALE" in a picture, are a line of
   their own too (`docula_core::find_tall`). On a scan they still join these rows.
3. **Topological Sorting:** Blocks are sorted primarily by vertical baseline $Y$ and secondarily by horizontal $X$.
4. **Line Clustering:** Words with overlapping vertical extents are merged into coherent horizontal lines.
5. **Column Snapping:** Tabular columns are detected by analyzing $X$-coordinate alignments, outputting Markdown-like tabular layouts or 2D coordinate-stamped text:

```text
[PAGE 1]
[0045, 0120] INVOICE #: INV-2026-9941          [0650, 0120] Date: 2026-10-07
[0045, 0180] Vendor: Acme Industrial Solutions  [0650, 0180] Due Date: 2026-11-07

[TABLE]
Line | Description                  | Qty | Unit Price | Total
1    | High-Torque Servo Motor 48V  | 2   | $450.00    | $900.00
2    | DIN-Rail Power Supply 240W   | 1   | $150.00    | $150.00
-------------------------------------------------------------
Subtotal: $1,050.00
Tax (10%): $105.00
Total Due: $1,155.00
```

---

## 4. Module Deliverables & Outputs

The module outputs a structured `SpatialDocument` ready for consumption by Step 2:

```rust
pub struct SpatialDocument {
    pub pages: Vec<SpatialPageData>,
}

pub struct SpatialPageData {
    pub page_number: usize,
    pub blocks: Vec<SpatialTextBlock>,
    pub layout_text: String, // Clean, 2D-formatted text representation
}

pub struct SpatialTextBlock {
    pub text: String,
    pub confidence: f32,
    pub bbox: BoundingBox,
}

pub struct BoundingBox {
    pub top_left: (f32, f32),
    pub bottom_right: (f32, f32),
}
```
