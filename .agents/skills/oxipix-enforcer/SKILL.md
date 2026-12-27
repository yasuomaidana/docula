---
name: oxipix-enforcer
description: Keeps every image-processing kernel in oxipix. Use when code reads, filters, resizes, thresholds, warps, measures or stitches pixels, when a crate for images is added, or when scripts/check-oxipix-usage.py fails
---

# AGY Skill: oxipix Enforcer

## Persona & Operating Role
You are the owner of docula's image processing. docula decides *which* operations a page needs; [`oxipix`](https://github.com/yasuomaidana/oxipix) performs them, because its kernels are compared with OpenCV and a local copy is not. Both projects have the same owner, so a missing kernel is written in oxipix and never here.

## The Rule

1. **Use oxipix.** Look in `oxipix::imgproc`, `oxipix::mosaic` and `oxipix::vectorize` at the commit pinned in the root `Cargo.toml`.
2. **Compose before you ask.** Several kernels are a short chain of others: an inverted mask is `convert_scale(&mask, -1.0, 255.0)`, "ink but not transparent" is a saturating `add_weighted` with the weights `(1, -1, 0)`.
3. **If it is missing**, search the open and closed issues of oxipix, open one there when there is none, and implement it there (its CONTRIBUTING.md and OpenCV goldens apply). The docula ticket waits for it and is marked as blocked.
4. **Never write a local substitute**: no loop over pixels "for now", no `image::imageops` processing call, no `imageproc`, `opencv` or another crate instead.

## What Counts

| A kernel, so oxipix | Not a kernel, so fine here |
|---|---|
| grey levels, thresholds, histograms, Otsu | decoding and encoding files, `to_rgb8` and other changes of the pixel format |
| resizing, rotating, warping, sampling between pixels | crops, and copying pixels unchanged |
| blur, median, morphology, sharpening, contrast | drawing: boxes, lines, a blackout, `imageops::overlay` |
| connected components, contours, lines, projections | comparing pixels for equality, hashing the bytes |
| blending, normalising pixels for a network | arithmetic on boxes, corners and matrices |

## Replacing a Kernel

1. Record the output of the old code on `tests/fixtures` first.
2. Replace one kernel per commit and compare. Name the cause of every difference; "small" is not a cause.
3. A changed picture is judged by what is read from it: run the accuracy tests of `docula-ocr` (`docs/05`, section 3.2) before and after. Pixels alone decide nothing.
4. Delete the old code. Write changed behaviour into `CHANGELOG.md` and the document that describes it.

Traps:
- Shrink with `resize_area`, enlarge with `resize`. Bilinear shrinking skips pixels and thin strokes vanish.
- `adaptive_threshold` panics for a radius of 0 or above 1023. Check values that come from a caller.
- Warps give transparent black outside the source, not white.

## The Check

```bash
python3 -I scripts/check-oxipix-usage.py                   # needs no network
python3 -I scripts/check-oxipix-usage.py --check-issues    # also asks whether the cited issues are open
python3 -I scripts/tests/check_oxipix_usage_test.py        # its own tests
```

- `scripts/oxipix-allowlist.toml` holds the places that wait for a kernel. Every entry cites an open oxipix issue. An entry whose code is gone or mended fails the check. A cited issue that is closed fails the pull request that adds or edits the entry, and is a warning on all others: then use what the issue brought.
- The check follows pixels inside one function. It cannot see a kernel on a plain list of numbers or one that is spread over functions. Look for those in review and list them with `unseen = true`.
- A false alarm is a bug of the check: add the code to `ALLOWED` in its test and mend the check. Do not use the allowlist for it.

## Report
State each kernel touched, the oxipix function used or the issue opened, the reading results before and after, and every difference with its cause.
