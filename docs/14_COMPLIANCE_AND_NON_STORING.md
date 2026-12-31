# Module 13: Edge Compliance, Non-Storing Directives & Data Redaction

## 1. Overview & Purpose

Enterprise document AI systems frequently process documents containing high-risk financial identifiers and Personally Identifiable Information (PII):
- Bank accounts, International Bank Account Numbers (IBAN), and credit/debit card numbers.
- National tax IDs, Social Security Numbers (SSNs), and government identifiers.
- Single-use authentication codes, ephemeral session tokens, and security hashes.

Traditional cloud-based OCR pipelines transmit raw document images and extracted text over external networks, introducing severe regulatory liabilities under **GDPR (Article 17 Right to Erasure / Article 32 Security of Processing)**, **HIPAA**, and **PCI-DSS**.

The **Edge Compliance, Non-Storing Directives & Data Redaction** module enforces strict, deterministic edge compliance in pure safe Rust:
1. **Zero Data Egress Invariant**: All buffers remain strictly confined to the local process memory; zero telemetry, zero external network socket calls.
2. **Declarative Struct Directives (`/// @censor`, `/// @ignore`, `/// @non-storing`)**: Developers annotate fields to control data visibility and persistence at compile time.
3. **Deterministic Spatial Blackout**: Hard pixel-level redaction overwrites raw in-memory pixmaps with opaque blackout masks (`[0, 0, 0, 255]`) and purges underlying text tokens prior to downstream storage or human review.
4. **Zero-Storage RAII Smart Pointer (`NonStored<T>`)**: Permits transient in-memory extraction and business validation (e.g., verifying a security token) while cryptographically zeroing memory on drop and guaranteeing exclusion from persistent serialization.

```mermaid
flowchart TD
    subgraph IngestionBoundary["1. Secure Process Boundary"]
        RawDoc[Input PDF / Pixmap] --> Render[Pure-Rust Rasterization: tiny-skia]
        Render --> PixelBuf[In-Memory RGBA Pixmap]
        PixelBuf --> OCR[Spatial OCR Pipeline]
        OCR --> Layout[Raw SpatialLayoutMap]
    end

    subgraph DirectivesRouter["2. Struct Directive Interception Engine"]
        TargetStruct["Rust Target Struct with /// @directive"]
        TomlRules["Docula.toml: Global Auto-Censor Regex"]
        
        Layout --> Redactor[Compliance Redactor Engine]
        PixelBuf --> Redactor
        TargetStruct --> Redactor
        TomlRules --> Redactor

        Redactor -->|/// @censor & Regex| Blackout["Spatial Pixel Blackout & Layout Token Purge"]
        Redactor -->|/// @ignore| IgnoreAction["Omit Spatial Region from LLM Prompt"]
    end

    subgraph ExecutionAndStorage["3. Extraction & Non-Storing Storage Gate"]
        Blackout --> SanitizedLayout[Sanitized SpatialLayoutMap]
        IgnoreAction --> SanitizedLayout
        
        SanitizedLayout --> LLM[Local LLM Inference: DFA Constrained]
        LLM --> Deser[Serde Deserialization into Target Struct]
        
        Deser --> NonStoringCheck{"Field Wrapped in NonStored<T> or @non-storing?"}
        NonStoringCheck -->|Yes| InFlightValidation["In-Memory Business Logic -> Zeroize on Drop"]
        NonStoringCheck -->|No| ColdStorageSafe["Safe Persistence to /data/corrections/"]
    end
```

---

## 2. Technical Stack & Pure-Rust Dependencies

| Crate | Version Target | Purpose |
|:---|:---|:---|
| `image` | `^0.25` | In-memory RGBA pixel buffer manipulation and spatial blackout rendering. |
| `schemars` | `^1.0` | Compile-time JSON schema generation and doc-comment directive inspection. |
| `serde` & `serde_json` | `^1.0` | Custom serialization policies excluding non-storing fields. |
| `zeroize` | `^1.8` | Cryptographic memory zeroization on drop (`ZeroizeOnDrop`) for ephemeral buffers. |
| `regex` | `^1.11` | Deterministic PII regular expressions applied during spatial preprocessing. |

---

## 3. Struct-Level Compliance Annotations

Developers decorate target extraction structs using standard Rust documentation comments. `docula-schema` extracts these directives via `schemars` reflection:

```rust
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use docula_core::NonStored;

#[derive(JsonSchema, Serialize, Deserialize, Debug, PartialEq)]
pub struct PayrollStatement {
    /// Employee legal full name.
    pub employee_name: String,

    /// Pay period end date (YYYY-MM-DD).
    pub period_end: String,

    /// Gross pay amount.
    pub gross_pay: f64,

    /// Net pay amount deposited.
    pub net_pay: f64,

    /// @censor
    /// Social Security Number / National ID; must be permanently blacked out on disk and in UI.
    pub ssn_or_national_id: String,

    /// @censor
    /// Direct deposit bank account / IBAN.
    pub direct_deposit_iban: Option<String>,

    /// @ignore
    /// Internal employer legal disclaimers and union notices; omitted from LLM prompt.
    pub legal_disclaimer: Option<String>,

    /// @non-storing
    /// One-time session verification code from document header; verified in-memory and never stored.
    pub payroll_verification_token: NonStored<String>,
}
```

### Directive Specifications:

| Directive Tag | Scope | Architectural Guarantee & Runtime Behavior |
|:---|:---|:---|
| `/// @censor` | PII / Sensitive Fields | **Spatial Blackout & Token Purge**: Permanently overwrites pixels within the bounding box with `[0, 0, 0, 255]`. Purges intersecting text spans from `SpatialLayoutMap` before the document is archived or passed to human review. |
| `/// @ignore` | Boilerplate / Layout Noise | **Prompt Omission**: Excludes matching spatial regions and text spans from the LLM context prompt entirely, reducing token spend. |
| `/// @non-storing` | Ephemeral Security Data | **Zero Persistence**: Value is deserialized into memory for active pipeline validation, but serializes to `null` or is omitted from JSON exports and cold feedback archives (`/data/corrections/`). |

---

## 4. Global Configuration & Defaults in `Docula.toml`

Global compliance policies and automatic regex filters are declared in `Docula.toml`:

```toml
[compliance]
zero_data_egress = true
ephemeral_image_ttl_seconds = 86400  # Discard raw image buffers after 24 hours

[compliance.auto_censor]
enabled = true
patterns = [
    { name = "iban", regex = "^[A-Z]{2}\\d{2}[A-Z0-9]{4}\\d{7}([A-Z0-9]?){0,16}$", action = "censor" },
    { name = "credit_card", regex = "^\\b(?:\\d[ -]*?){13,16}\\b$", action = "censor" },
    { name = "ssn", regex = "^\\b\\d{3}-\\d{2}-\\d{4}\\b$", action = "censor" }
]

[compliance.storage]
redact_cold_archive = true          # Enforce pixel blackouts before writing to /data/corrections/
strip_non_storing_fields = true     # Strip NonStored<T> fields during serialization
```

### 4.1 Card numbers and article numbers

`CensorPattern::default_credit_card` censors the whole line, or the whole span, in which it finds a card number:

| Written as | Censored when |
|---|---|
| 13 to 16 digits with any blanks or dashes between them, also hard spaces and en dashes | always, except in the line of an article (below) and in a UUID |
| 17 to 19 digits without separators | they begin like a card and pass the check of card numbers (Luhn) |
| groups with points, slashes, commas, underscores or the sides of boxes between them | they stand in the groups of a card (4-4-4-4, 4-6-5, 4-6-4, and longer ones), or begin like a card, have one kind of separator and pass the check |
| groups with other signs between them: `:`, `;`, `*`, `~`, `=`, `+`, `'`, `\` and brackets | they stand in the groups of a card, begin like a card and pass the check |
| letters directly at the number: `VISA4111111111111111` | it begins like a card and passes the check; or it has the groups of a card; or the line names a kind of card |
| up to half of the digits read as letters: `41l1 1111 1111 1111` | as in the row above; when the check fails, two letters at most |
| cut into spans on one row | the row read as one line has a card number, in the groups of a card or in two spans. No other number may stand beside it when it fails the check, or when its two spans are not cut like the groups of a card, such as 8 and 8 digits. Or a kind of card is named on the row or on the row above |
| one digit in each span, as in the boxes of a form | it passes the check and begins at the first box or behind a wider gap; or it passes the check and a kind of card, `CVV` or `CVC` is named on the page; or a kind of card is named on the row or on the row above |
| cut into rows below each other | it passes the check, and no other number stands directly above or below; or a kind of card is named on it or on the row above |

Characters that nobody sees, such as a zero-width joiner or a mark for the direction of the text, count as blanks. Full-width, Arabic,
Persian, Devanagari, Bengali and Thai digits count as digits. Rows are the lines that the model gets. Text on its side is a row of its
own, so a note at the margin does not hide a card. When large letters reach several rows, such as "SALE" beside a table, the page is judged
with and without them.

**Columns of a table.** Two numbers side by side are not joined when two other rows have numbers of the same lengths in the same columns
and most of those are no card numbers together. This does not hold for the groups of a card, for parts that nearly touch (less than 0.6
of their height apart, as when OCR cuts a number), and on a page that names a card anywhere.

A number that begins like a card and is 17 to 19 digits long, in one piece, but fails the check is only censored when the line names a
kind of card. So a CLABE, a parcel number or an order number stays nine times in ten or more. A CLABE with the right check digit
stays when its name stands before it, unless it passes the check and a card is named too. An IBAN in one piece within a line, the UUID
of a CFDI and amounts stay as well. An IBAN alone in a span is censored by its own pattern, and one in groups of four mostly by the
first rule of the table.

The document also goes to review ("1 censored line looks like a card number, but may be another number") when the number is in doubt:
it fails the check, so it is another number or a card with a misread digit; a digit was read as a letter; other letters than the name
of a card stand at it; it is an EAN-13 or may be a CLABE; or it was put together from rows below each other without the name of a card.

**The line of an article.** Many receipts print an EAN-13 in front of each article, which has 13 digits too. A leaked card number is
far worse than a censored article number, so such a line is kept only when **all its digits are explained**:

- The line begins with the article number: one group of 13 digits with the check digit of an EAN-13. The name follows, perhaps behind
  a quantity of one or two digits.
- Every other digit belongs to a quantity or a size (`2`, `600ML`, `12/24`, `0.350`), eight digits in all at most, or to one of up to
  three prices with cents. Two numbers side by side that are no prices are not explained.
- The line names no kind of card, such as `VISA` or `tarjeta`.
- No text in front of it, on the same row or on the rows just above (within three line heights), names a kind of card or ends with
  three to six digits: they could be the first part of a card number that was cut in two. Amounts, dates and times do not count. One
  or two digits, or digits with words behind them, count when they are a card number together with the article number.

What else is asked depends on the first digits, because payment cards begin with 3 to 6 or 22 to 27:

| The article number begins | The line is kept when |
|---|---|
| in another way, such as `750` (Mexico) | a price ends the line; or the number fails the check of card numbers (Luhn) and the line has no word or date of a payment |
| like a card, such as `400` (Germany) | a price ends the line, the number fails the check of card numbers, no quantity stands behind it, and the line has no word or date of a payment, such as `total`, `pago` or `12/27` |

**These correct documents still go to review:** about one article in ten whose number begins like a card and passes the check of card
numbers by chance, which is two in three German receipts with ten articles, and all such articles when the price stands in a column of
its own; article numbers alone in a column or behind the name of the article; an article under a row that ends with three to six digits,
such as `SHAMPOO 400`, `Folio 4521` or `C.P. 06600`; and any other number of 13 to 16 digits, such as the one under the bar code of the
receipt, nine times in ten. Of the numbers that begin like a card, one in ten passes the check by chance: a parcel or order number of
that length, a CLABE that begins with 646 or 638 without its name, and, without prices, the codes of a few articles below each other
when they have 13 to 19 digits together. So do four columns of whole
numbers with four digits each, when the first begins like a card, one in three pages with ten rows of 16 digits in boxes, and one
row in ten with 18 digits or more in boxes, such as an account number or a tax number with a date.

**What can still leak:**

- a number of 17 to 19 digits in one piece, or with letters that name no card, that has a misread digit;
- a card with more than two digits read as letters that fails the check, or with other look-alikes than `O o D Q l I i Z z S s G b B g q`;
- a card with different separators in unusual groups, such as `411.111/1111 11-1111`;
- a card in two columns of a table, in other groups than those of a card, when the page names no kind of card and most other
  rows hold no cards in these columns;
- a card of issuers that are rare: Maestro with 13 to 15 digits outside of `5018`, `5020`, `5038`, `5893`, `6304`, `6759` and `6761` to
  `6763`, UnionPay with 14 or 15 digits, Visa with 18, UATP (`1`) and old JCB (`2131`, `1800`), in the forms that need the first digits
  of a card. With blanks or dashes, or in one piece of 13 to 16 digits, they are censored;
- a card in boxes of two digits each, when no kind of card is named near it;
- a card in boxes of one digit behind other boxes with digits in the same step, when the page names no kind of card;
- a card with an `x`, or with superscript digits, between or in its groups;
- a card of which one part is raised by a sixth to two thirds of its height, so that the part is a row of its own (one page in ten);
- a card with a tall word on its side between two of its parts, on a page with almost no other text;
- a card cut into parts of one to four digits in other groups than those of a card, when a part is so narrow that it looks like text on
  its side: about a third narrower than the other print;
- a card cut into rows with a misread digit, or with words between its parts, when no kind of card is named near it.

And since article numbers are kept: an old card of 13 digits with a misread digit, or the last 13 digits of a longer card whose first
part was not recognised, if the check digit of an EAN-13 fits by chance (one in ten) and the line looks like that of an article in every
other way. A card behind an article number can also pass when three or more misread characters make its digits look like quantities,
sizes and prices, such as `3.30 3.02 51x738` (less than one in a thousand of the cards that were misread so badly).

A pattern of your own from `CensorPattern::new` matches exactly as it is written. `ExemplarSanitizer` has the same rules, also for
spans that hold parts of one number and for numbers in JSON, and masks article numbers too. It does not see a number that is cut over
several JSON strings (DOCULA-95).

### 4.2 What reaches the model

**Tax numbers, phone numbers, e-mail addresses, names and addresses go to the model**, from pages, codes and examples: the extraction
needs them. The default patterns censor only card numbers, an IBAN that stands alone, and US Social Security Numbers. While
`enable_redaction` is on, which is the default, the same patterns hold for every part of the prompt:

| Part of the prompt | What is done |
|---|---|
| Text of the page | censored span by span, as above |
| Content of an optical code, and its payment fields | each censored value is replaced by `[MASKED]`, the rest stays |
| Examples: text, JSON answer and document type | the same; where a page loses a whole span, the example has `[MASKED]`. The keys of the JSON stay |
| Text of other documents from the index of `RagRetriever` | like a code |
| Errors of an answer that is asked for again | not censored: they quote the answer of the model, which saw censored text only |
| JSON schema with its descriptions | not censored: it is written by the developer |
| File name, document id, metadata of the file and of examples, reasons for review, corrections of reviewers | not in the prompt. A correction gets there as an example |
| Pictures | not in the prompt |

**To censor more**, add a pattern of your own. It holds for all four kinds of text:

```rust
let mut redactor = ComplianceRedactor::default();
redactor.add_pattern(CensorPattern::new(
    "rfc",
    r"\b[A-ZÑ&]{3,4}\d{6}[A-Z0-9]{3}\b",
    ActionDirective::Censor,
)?);
let pipeline = DoculaPipeline::builder()
    .with_compliance_redactor(redactor)
    .build();
```

A page loses the whole span in which the pattern matches; the other texts lose only the match. Of a card number that is cut into
rows they lose each of these rows. A pattern with `^` and `$` is tried on
each line of a code and on each part of it, such as the values of a link, and so are the fields of a payment code. A model that sees
`[MASKED]` is told what it stands for. An example whose answer holds `[MASKED]` can still teach it to answer that, so censor a value only
when you do not want it extracted. If an answer holds `[MASKED]`, the document goes to review.

The result and the comparison with the payment codes use the complete values, inside the process. If a masked number may be no card number, the
document goes to review; for an example, `exemplar_doubts` says so. An EAN or UPC bar code holds an article number, so it is not judged as a card number.
The billing information of a Swiss QR-bill (`//S1/…`) is judged field by field. A code is read without a mistake, so a number of 13 digits
or more in one piece in a link stays when it cannot be a card number: it fails the check, or no card begins like it. This does not hold
beside other digits, or in a line that names a kind of card.

**These correct documents still go to review:** those with a number of 13 to 16 digits in a code outside of a link, nine times in ten.
Examples are Code 128 with a parcel number, the 14 digits on a carton (ITF), and the phone number of a contact with its country code
(`+49 819 26154811`). A page with such a number goes to review too.

**What can still leak from a code or an example:** besides what leaks from a page:

- a value that is packed or encoded, except for `%40` and the like in links; also one that is encoded twice (`%2534111…`);
- in a link of a code, a card of an issuer that is not known here, such as Uzcard (`8600`) or Humo (`9860`): a page censors it, because it
  has 16 digits;
- a card number or IBAN in a key of the JSON, because the keys stay;
- a card number cut over several fields or items of a list, such as `a=4111&b=1111&…` or `["4111", "1111", "1111", "1111"]`;
- a card number written as a number with decimals, such as `4111111111111111.0`;
- a misread number that only the name of a card gives away (17 to 19 digits), when that name is not its key or the key of the object
  directly around it.

---

## 5. Non-Storing & Ephemeral Field Architecture

### 5.1 The `NonStored<T>` Smart Pointer
`docula-core` provides `NonStored<T>` wrapped with RAII memory zeroization:

```rust
use std::ops::{Deref, DerefMut};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A memory-safe container for ephemeral values that are extracted and validated
/// in-memory but zeroed out on drop and excluded from persistent storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonStored<T: Zeroize>(pub Option<T>);

impl<T: Zeroize> NonStored<T> {
    pub fn new(val: T) -> Self {
        NonStored(Some(val))
    }

    pub fn value(&self) -> Option<&T> {
        self.0.as_ref()
    }

    pub fn take(mut self) -> Option<T> {
        self.0.take()
    }
}

impl<T: Zeroize> Deref for NonStored<T> {
    type Target = Option<T>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: Zeroize> DerefMut for NonStored<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T: Zeroize> Drop for NonStored<T> {
    fn drop(&mut self) {
        if let Some(mut val) = self.0.take() {
            val.zeroize();
        }
    }
}

// 1. Deserializes seamlessly from LLM JSON output
impl<'de, T: serde::Deserialize<'de> + Zeroize> serde::Deserialize<'de> for NonStored<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        T::deserialize(deserializer).map(|val| NonStored(Some(val)))
    }
}

// 2. Serializes to None / null (or skipped with skip_serializing_if)
impl<T: Zeroize> serde::Serialize for NonStored<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_none()
    }
}

// 3. Transparently reflects inner schema for LLM structured extraction
impl<T: schemars::JsonSchema + Zeroize> schemars::JsonSchema for NonStored<T> {
    fn schema_name() -> String {
        T::schema_name()
    }
    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        T::json_schema(gen)
    }
}
```

---

## 6. Spatial Blackout & Redaction Implementation

When a field is annotated with `/// @censor` or matches auto-censor regex rules, the compliance redactor operates on both image pixels and layout text tokens:

```rust
use image::{Rgba, RgbaImage};
use docula_core::{BoundingBox, SpatialSpan};

pub struct ComplianceRedactor;

impl ComplianceRedactor {
    /// Overwrites all pixels inside the bounding box with pure black [0, 0, 0, 255].
    pub fn apply_pixel_blackout(image: &mut RgbaImage, bbox: &BoundingBox) {
        let (width, height) = image.dimensions();
        let x0 = (bbox.top_left.x * width as f32).clamp(0.0, width as f32) as u32;
        let y0 = (bbox.top_left.y * height as f32).clamp(0.0, height as f32) as u32;
        let x1 = (bbox.bottom_right.x * width as f32).clamp(0.0, width as f32) as u32;
        let y1 = (bbox.bottom_right.y * height as f32).clamp(0.0, height as f32) as u32;

        for y in y0..y1 {
            for x in x0..x1 {
                image.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
    }

    /// Purges all text spans that overlap with the redacted bounding box.
    pub fn purge_intersecting_spans(spans: &mut Vec<SpatialSpan>, redacted_bbox: &BoundingBox) {
        spans.retain(|span| {
            let overlaps = span.bbox.intersects(redacted_bbox);
            !overlaps
        });
    }
}
```

---

## 7. Testing & Verification

1. **Spatial Pixel Blackout Verification**:
   - `test_pixel_blackout_bounds()`: Asserts that all pixels within $[x_0, y_0, x_1, y_1]$ are `[0, 0, 0, 255]` while perimeter pixels remain unchanged.
2. **Text Span Purge Verification**:
   - `test_purge_intersecting_spans()`: Ingests layout spans; validates that text tokens inside the redacted bounding box are cleanly purged.
3. **Non-Storing Serialization Invariant**:
   - `test_non_stored_serialization_omits_field()`: Confirms `serde_json::to_string` serializes `NonStored<String>` as `null` or skips it.
4. **Zeroize on Drop Memory Scrubbing**:
   - `test_non_stored_memory_zeroized_on_drop()`: Validates that memory buffer allocated to sensitive data is zeroed when dropped.
