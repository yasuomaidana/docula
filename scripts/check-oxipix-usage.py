#!/usr/bin/env python3
"""Fails when docula processes pictures itself instead of with oxipix (DOCULA-57).

A kernel that oxipix lacks is implemented in oxipix, never here. Until that is released, a place may stand in
scripts/oxipix-allowlist.toml, and every entry there cites an open issue of the oxipix repository.

What is reported, in the library code of every crate (tests, benches and examples may do what they like):
  imageops   a call that computes pixels in the `image` crate: resize, blur, grayscale, ...
  foreign    a use of another image-processing crate: `imageproc`, `rten_imageproc`, `opencv`
  per-pixel  a function that reads pixels in a loop or closure and uses their values for more than the below
  dependency a workspace crate that depends on `imageproc` or `opencv`
  cool-japan a resolved package whose repository is under github.com/cool-japan
  allowlist  an entry without an open issue, for code that is gone, or that is not needed any more

Reading and writing files, cropping, copying pixels or channels, painting colours and testing pixels for equality are not
kernels. The per-pixel check follows names inside one function. It does not see
  - a kernel that works on a plain list of numbers (`fn f(level: &[f32])`) or that is spread over functions
  - copies from a calculated place: a nearest-neighbour resize, a rotation or a flip by hand
  - `gray.iter()`, `.rows()` or `.to_vec()` of a picture whose type is not written in the function, as for a field
  - pictures of other crates (`Pixmap::data_mut`), macros, and closures in a `static`
  - `to_luma8()` of the `image` crate
Reviewers look for those, and such a place gets an allowlist entry with `unseen = true`.

Usage: python3 -I scripts/check-oxipix-usage.py [--check-issues [--base REF]] [--root DIR] [--metadata FILE]
  --check-issues  asks api.github.com whether every cited issue is open (GITHUB_TOKEN is used when it is set). One that is
                  not open is a warning, because it can be closed at any time by a change in another repository.
  --base          the commit a change is compared with: for entries that the change adds or edits it is an error
  --metadata      output of `cargo metadata`, instead of running it; `none` skips the two dependency checks
"""

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys
import tomllib
import urllib.error
import urllib.request

ALLOWLIST = "scripts/oxipix-allowlist.toml"
ISSUE = re.compile(r"https://github\.com/yasuomaidana/oxipix/issues/(\d+)")

# --- Rust source as tokens -------------------------------------------------------------------------------------

TOKEN = re.compile(
    r"""(?P<skip>\s+|//[^\n]*)
      | (?P<block>/\*)
      | (?P<raw>b?r(?P<hashes>\#*)")
      | (?P<text>b?"(?:\\.|[^"\\])*")
      | (?P<char>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[^}]*\}|.)|[^'\\])')
      | (?P<life>'[A-Za-z_]\w*)
      | (?P<number>\d(?:[\w]|\.(?=\d))*)
      | (?P<name>(?:r\#)?[A-Za-z_]\w*)
      | (?P<op><<=|>>=|\.\.=|\.\.\.|->|=>|::|&&|\|\||==|!=|<=|>=|\+=|-=|\*=|/=|%=|\^=|&=|\|=|<<|\.\.|.)
    """,
    re.VERBOSE | re.DOTALL,
)


class Token:
    __slots__ = ("kind", "line", "text")

    def __init__(self, kind, text, line):
        self.kind, self.text, self.line = kind, text, line


def tokenize(source):
    """The tokens without comments. The content of strings is dropped."""
    tokens, at, line = [], 0, 1
    while at < len(source):
        match = TOKEN.match(source, at)
        kind, end = match.lastgroup, match.end()
        if kind == "block":
            depth, end = 1, at + 2
            while depth and end < len(source):
                if source.startswith("/*", end):
                    depth, end = depth + 1, end + 2
                elif source.startswith("*/", end):
                    depth, end = depth - 1, end + 2
                else:
                    end += 1
        elif match.group("raw"):
            close = source.find('"' + match.group("hashes"), end)
            end = len(source) if close < 0 else close + 1 + len(match.group("hashes"))
            tokens.append(Token("text", '""', line))
        elif kind == "text":
            tokens.append(Token("text", '""', line))
        elif kind != "skip":
            tokens.append(Token(kind, match.group(), line))
        line += source.count("\n", at, end)
        at = end
    return tokens


OPEN, CLOSE = {"(": ")", "[": "]", "{": "}"}, {")", "]", "}"}


def partners(tokens):
    """For every bracket, the index of the one it belongs to."""
    pairs, stack = {}, []
    for i, token in enumerate(tokens):
        if token.kind != "op":
            continue
        if token.text in OPEN:
            stack.append(i)
        elif token.text in CLOSE and stack:
            pairs[i] = stack.pop()
            pairs[pairs[i]] = i
    return pairs


def without_tests(tokens):
    """Drops every item under an attribute that makes it test code."""
    pairs, kept, i = partners(tokens), [], 0
    while i < len(tokens):
        if tokens[i].text == "#" and i + 1 < len(tokens) and tokens[i + 1].text == "[" and i + 1 in pairs:
            end = pairs[i + 1]
            inside = [t.text for t in tokens[i + 2 : end]]
            if inside in (["test"], ["rstest"], ["cfg", "(", "test", ")"]):
                i = end + 1
                while i < len(tokens) and tokens[i].text not in (";", "{"):
                    i = pairs[i] + 1 if tokens[i].text in ("(", "[") and i in pairs else i + 1
                i = (pairs.get(i, i) if i < len(tokens) else i) + 1
                continue
        kept.append(tokens[i])
        i += 1
    return kept


def functions(tokens):
    """`(name, first, last)` of every function with a body; an inner function comes after the one around it."""
    pairs, found = partners(tokens), []
    for i, token in enumerate(tokens[:-1]):
        if token.kind != "name" or token.text != "fn" or tokens[i + 1].kind != "name":
            continue
        j = i + 2
        while j < len(tokens) and tokens[j].text not in ("{", ";"):
            j = pairs.get(j, j) + 1 if tokens[j].text in ("(", "[") else j + 1
        if j < len(tokens) and tokens[j].text == "{" and j in pairs:
            found.append((tokens[i + 1].text, i, pairs[j]))
    return found


# --- calls that compute pixels elsewhere -----------------------------------------------------------------------

IMAGEOPS = set(
    "resize thumbnail blur blur_advanced fast_blur filter3x3 unsharpen contrast brighten huerotate grayscale "
    "grayscale_alpha grayscale_with_type grayscale_with_type_alpha invert dither index_colors contrast_in_place "
    "brighten_in_place huerotate_in_place interpolate_bilinear interpolate_nearest sample_bilinear sample_nearest "
    "rotate90 rotate180 rotate270 rotate180_in_place flip_horizontal flip_vertical flip_horizontal_in_place "
    "flip_vertical_in_place colorops".split()
)
# Methods of `DynamicImage` that nothing else has, and those whose name others use too.
METHODS = set("resize_exact resize_to_fill thumbnail_exact adjust_contrast huerotate unsharpen filter3x3 fast_blur".split())
COMMON_METHODS = set("resize thumbnail blur grayscale invert brighten rotate90 rotate180 rotate270 fliph flipv".split())
FOREIGN = {"imageproc", "rten_imageproc", "opencv"}


def statement_bounds(tokens, at):
    start = at
    while start and tokens[start - 1].text not in (";", "{", "}"):
        start -= 1
    while at < len(tokens) and tokens[at].text not in (";", "{", "}"):
        at += 1
    return start, at


def imageops_names(tokens):
    """`imageops` and what the file renames it to."""
    renamed = zip(tokens, tokens[1:], tokens[2:])
    return {"imageops"} | {new.text for old, word, new in renamed if old.text == "imageops" and word.text == "as"}


def names_of_type(tokens, types):
    """Parameters and variables declared as one of `types`: `a: &T`, `let a = T::new()`."""
    found = set()
    for i, token in enumerate(tokens):
        if token.text in types:
            j = i - 1
            while j > 0 and (tokens[j].text in ("&", "mut", "::", "image") or tokens[j].kind == "life"):
                j -= 1
            if j > 0 and tokens[j].text in (":", "=") and tokens[j - 1].kind == "name":
                found.add(tokens[j - 1].text)
    return found


def names_of_glob(texts, modules):
    """The functions that `use image::imageops::*` brings into the file."""
    has_glob = any(a in modules and (b, c) == ("::", "*") for a, b, c in zip(texts, texts[1:], texts[2:]))
    return IMAGEOPS if has_glob else set()


def is_picture_method(tokens, i, dynamic):
    """Whether token `i` is a method of `DynamicImage` that computes pixels. `dynamic` are the names of that type."""
    start, end = statement_bounds(tokens, i)
    is_dynamic = tokens[i - 2].text in dynamic or any(
        t.text in ("DynamicImage", "FilterType") for t in tokens[start:end]
    )
    return tokens[i].text in METHODS or (tokens[i].text in COMMON_METHODS and is_dynamic)


def calls_elsewhere(tokens):
    """`(kind, index, message)` for the rules `imageops` and `foreign`."""
    pairs, modules = partners(tokens), imageops_names(tokens)
    dynamic = names_of_type(tokens, {"DynamicImage"})
    texts = [t.text for t in tokens]
    imported = names_of_glob(texts, modules)
    for i, (text, following) in enumerate(zip(texts, texts[1:])):
        before = texts[i - 1] if i else ""
        if text in FOREIGN and (following in ("::", "as") or before == "crate"):
            yield "foreign", i, f"uses `{text}`"
        elif text in modules and following == "::":
            # One name, or the names of a `use` group.
            for j in range(i + 2, pairs.get(i + 2, i + 2) + 1):
                if texts[j] in IMAGEOPS:
                    yield "imageops", j, f"`imageops::{texts[j]}`"
        elif text in imported and following == "(" and before not in (".", "::", "fn"):
            yield "imageops", i, f"`{text}` from `imageops::*`"
        elif before == "." and following == "(" and is_picture_method(tokens, i, dynamic):
            yield "imageops", i, f"`.{text}()` of the `image` crate"


# --- values of pixels ------------------------------------------------------------------------------------------

READS = set(
    "get_pixel get_pixel_mut get_pixel_checked unsafe_get_pixel pixels pixels_mut enumerate_pixels "
    "enumerate_pixels_mut par_pixels par_pixels_mut par_enumerate_pixels par_enumerate_pixels_mut".split()
)
BUFFERS = {"as_raw", "into_raw", "as_flat_samples"}
# Reads when the receiver is declared as a picture; other types have these methods too.
IMAGE_READS = set(
    "iter iter_mut chunks_exact chunks_exact_mut par_chunks par_chunks_mut to_vec into_vec rows rows_mut".split()
)
IMAGE_TYPES = {"GrayImage", "RgbImage", "RgbaImage", "ImageBuffer"}
# Their closure gets the plane as its second parameter.
PLANES = {"map_rgb_channels", "map_rgba_channels", "map_rgb_planes"}
# What these return says something about a picture and is not a pixel.
FACTS = set(
    "len width height dimensions is_empty count any all position is_some is_none first_chunk dims clone_from "
    "capacity".split()
)
ARITHMETIC = {"+", "-", "*", "/", "%", "<<", "+=", "-=", "*=", "/=", "<", ">", "<=", ">=", "^"}
# Methods that calculate with a value or a whole pixel.
MATH = set(
    "abs_diff clamp min max saturating_sub saturating_add saturating_mul wrapping_add wrapping_sub wrapping_mul "
    "mul_add sqrt powi powf pow round abs apply apply_without_alpha invert to_luma".split()
)
# Their closure gets what was collected so far as its first parameter.
FOLDS = {"fold", "try_fold", "rfold", "try_rfold", "scan"}
KEYWORDS = set("return in if else match while let mut ref move as break for loop unsafe where fn dyn impl".split())


class Pixels:
    """Follows the names that hold pixels through one function."""

    def __init__(self, tokens, first, last):
        self.tokens = tokens[first : last + 1]
        self.pairs = partners(self.tokens)
        self.images = names_of_type(self.tokens, IMAGE_TYPES)
        self.names = set()
        size = -1
        while size != len(self.names):
            size = len(self.names)
            self._spread()

    def text(self, i):
        return self.tokens[i].text if 0 <= i < len(self.tokens) else ""

    def is_read(self, i):
        """Whether pixels are read at token `i`: `img.pixels()`, `img[(x, y)]`, `gray.iter()`."""
        text, following = self.text(i), self.text(i + 1)
        if self.text(i - 1) == "." and following == "(":
            # `store.pixels("page")` is something else.
            has_arguments = self.pairs.get(i + 1) != i + 2
            return text in BUFFERS or (text in READS and has_arguments == ("get" in text))
        if text in self.images:
            return (following == "[" and self.text(i + 2) == "(") or (
                following == "." and self.text(i + 2) in IMAGE_READS
            )
        return text in self.names and self.text(i - 1) != "."

    def is_operand(self, i):
        """Whether an expression can end at token `i`, so that `*` or `(` after it is a product or a call."""
        return self.text(i) in (")", "]", "?") or (
            0 <= i < len(self.tokens) and self.tokens[i].kind in ("name", "number") and self.text(i) not in KEYWORDS
        )

    def _follow(self, i, last):
        """The method chain after the read at `i`, up to `last`: `(end, takes a value out, calculates, is only a fact)`."""
        is_value, at = False, i + 1
        while at < last:
            text, following = self.text(at), self.text(at + 1)
            if text in ("(", "[") and at in self.pairs:
                inside = [t.text for t in self.tokens[at + 1 : self.pairs[at]]]
                # `raw[a..b]` is still a buffer and `img[(x, y)]` a whole pixel.
                is_value |= text == "[" and inside[:1] != ["("] and not {"..", "..="} & set(inside)
                at = self.pairs[at] + 1
            elif text == "::":
                at = self._skip_to(at, ("(", ";"), ())
            elif text == "." and following in FACTS:
                return at, False, False, True
            elif text == "." and following in MATH:
                return at, True, True, False
            elif text in (".", "?"):
                is_value |= following == "0"
                at += 2 if text == "." else 1
            else:
                break
        return at, is_value, False, False

    def holds_pixels(self, first, last):
        """Whether the expression in `first..last` gives pixels. What a function makes of its arguments does not."""
        i = first
        while i < last:
            is_call = self.text(i) in ("(", "[") and i > first and self.is_operand(i - 1)
            if is_call and self.text(i - 1) != "zip":
                i = self.pairs.get(i, i)
            elif self.is_read(i) and not self._follow(i, last)[3]:
                return True
            i += 1
        return False

    def _names(self, first, last):
        """The names in every top-level part of a pattern, `_` and `..` included."""
        parts, depth, typed_at = [[]], 0, None
        for i in range(first, last):
            text = self.text(i)
            depth += (text in ("<", "(", "[")) - (text in (">", ")", "]"))
            if text == ":":
                typed_at = depth
            elif text == "," and typed_at == depth:
                typed_at = None
            if text == "," and depth == 0:
                parts.append([])
            is_name = self.tokens[i].kind == "name" and text not in KEYWORDS and (text[0].islower() or text[0] == "_")
            if typed_at is None and (text == ".." or (is_name and self.text(i + 1) not in ("(", "::"))):
                parts[-1].append(text)
        return parts

    def _bind(self, first, last, drop):
        """Marks the names of a pattern. `drop` is how many leading names are positions, in every part of it."""
        for names in self._names(first, last):
            if ".." in names:
                # `(.., p)` leaves out what `(_, _, p)` counts.
                at = names.index("..")
                names[at : at + 1] = ["_"] * (drop + 2 - len(names))
            self.names.update(name for name in names[drop:] if name not in ("_", ".."))

    def _positions(self, first, last):
        """How many leading names of the next pattern are positions, from the calls in `first..last`."""
        texts = [t.text for t in self.tokens[first:last]]
        dropped = 2 if any(text in READS and "enumerate" in text for text in texts) else 0
        return dropped + ("enumerate" in texts)

    def _spread(self):
        for i, token in enumerate(self.tokens):
            if token.text == "let":
                self._spread_let(i)
            elif token.text == "for" and self.text(i + 1) != "<":
                self._spread_for(i)
            elif token.text == "|" and self.text(i - 1) in ("(", ",", "move"):
                self._spread_closure(i)

    def _skip_to(self, i, stops, brackets):
        """The first of `stops` from `i` on that is not inside one of the `brackets`."""
        while i < len(self.tokens) and self.text(i) not in stops:
            i = self.pairs[i] + 1 if self.text(i) in brackets and i in self.pairs else i + 1
        return i

    def _spread_let(self, i):
        j = self._skip_to(i + 1, ("=", ";", "{"), ("(", "["))
        if self.text(j) != "=":
            return
        # The value of `if let` and `while let` ends where the block begins.
        is_condition = self.text(i - 1) in ("if", "while", "&&")
        end = self._skip_to(j + 1, (";", "{", "&&") if is_condition else (";",), OPEN)
        value = j + 1
        if self.text(value) == "|":
            # `let pixel = |x, y| image.get_pixel(x, y);` gives a pixel wherever it is called.
            value = self._skip_to(value + 1, ("|",), ()) + 1
        # The names inside a block are followed on their own.
        if self.text(value) not in ("||", "move", "{") and self.holds_pixels(value, end):
            self._bind(i + 1, j, 0)

    def _spread_for(self, i):
        j = self._skip_to(i + 1, ("in",), ())
        end = self._skip_to(j + 1, ("{",), ("(", "["))
        if self.holds_pixels(j + 1, end):
            self._bind(i + 1, j, self._positions(j + 1, end))

    def _spread_closure(self, i):
        close = i + 1
        while close < len(self.tokens) and self.text(close) != "|":
            close += 1
        # `receiver.method(|...|`: the parameters come from the receiver.
        call = i - 1
        while call > 0 and self.text(call) != "(":
            call = self.pairs[call] - 1 if self.text(call) in CLOSE and call in self.pairs else call - 1
        if self.text(call - 1) in PLANES:
            parameters = [t.text for t in self.tokens[i + 1 : close] if t.kind == "name"]
            self.names.update(parameters[1:2])
            return
        start = self._chain_start(call - 1)
        if self.text(call - 2) == "." and self.holds_pixels(start, call - 1):
            first = i + 1
            if self.text(call - 1) in FOLDS:
                # What is collected comes first, then the pixel.
                first = min(self._skip_to(first, (",",), OPEN) + 1, close)
            self._bind(first, close, self._positions(start, call - 1))

    def _chain_start(self, i):
        """Where the method chain that ends at `i` begins."""
        if self.tokens[i - 1].kind in ("name", "number") and self.text(i - 1) not in KEYWORDS:
            i -= 1
        while i > 0:
            before = self.text(i - 1)
            if before in (")", "]") and i - 1 in self.pairs:
                i = self.pairs[i - 1]
            elif before == "?" or before in (".", "::") or (self.tokens[i - 1].kind in ("name", "number") and (
                self.text(i) in (".", "(", "[", "::", "?")
            ) and before not in KEYWORDS):
                i -= 1
            else:
                return i
        return i

    def _is_in_array(self, i):
        """Whether the innermost bracket around token `i` is that of an array, as in `Luma([p[3]])`."""
        while i > 0 and self.text(i) not in OPEN:
            i = self.pairs.get(i, i) - 1
        return self.text(i) == "[" and not self.is_operand(i - 1)

    def is_calculated(self, i):
        """Whether the value read at `i` is used for more than a copy or a test for equality."""
        end, is_value, calculates, is_fact = self._follow(i, len(self.tokens))
        if calculates or is_fact:
            return calculates
        k = (i if self.text(i) in self.names | self.images else self._chain_start(i)) - 1
        while self.text(k) in ("&", "mut") or (self.text(k) in ("*", "-") and not self.is_operand(k - 1)):
            k -= 1
        before, after = self.text(k), self.text(end)
        is_element = before in ("[", ",") and after in ("]", ",") and self._is_in_array(k)
        if {before, after} & {"==", "!="} or after == "=" or (before, after) == ("=", ";") or is_element:
            return False
        is_converted = after == "as" or (before == "(" and (self.text(k - 2), self.text(k - 1)) == ("::", "from"))
        return is_value or is_converted or after in ARITHMETIC or before in ARITHMETIC

    def calculation(self):
        """Index in the function of the first pixel that is calculated with, or None."""
        if not any(t.text in ("for", "while", "loop", "|") for t in self.tokens):
            return None
        return next((i for i in range(len(self.tokens)) if self.is_read(i) and self.is_calculated(i)), None)


# --- the checks ------------------------------------------------------------------------------------------------


class Finding:
    def __init__(self, rule, path, line, item, message):
        self.rule, self.path, self.line, self.item, self.message = rule, path, line, item, message

    def __str__(self):
        place = f"{self.path}:{self.line}: " if self.line else (f"{self.path}: " if self.path else "")
        return f"{place}[{self.rule}] {self.message}"


def check_source(path, source):
    """The findings of one Rust file and the names of its functions."""
    tokens = without_tests(tokenize(source))
    bodies, found = functions(tokens), []

    def around(i):
        """The innermost function around token `i`; `use` stands for the head of the file."""
        inside = [body for body in bodies if body[1] <= i <= body[2]]
        return inside[-1][0] if inside else "use"

    for rule, i, message in calls_elsewhere(tokens):
        found.append(Finding(rule, path, tokens[i].line, around(i), f"{message} in `{around(i)}`"))
    for name, first, last in bodies:
        at = Pixels(tokens, first, last).calculation()
        if at is not None:
            line = tokens[first + at].line
            found.append(Finding("per-pixel", path, line, name, f"`{name}` calculates with pixels"))
    return found, {name for name, _, _ in bodies} | {"use"}


def library_files(root):
    """The `src` directories of the root crate and of every crate in `crates`."""
    for source in [root / "src", *sorted(root.glob("crates/*/src"))]:
        yield from sorted(source.rglob("*.rs"))


def apply_allowlist(entries, findings, functions_of):
    """The findings that no entry covers, and one for each entry that is wrong."""
    left, used = [], set()
    for finding in findings:
        keys = [i for i, e in enumerate(entries) if (e.get("path"), e.get("item")) == (finding.path, finding.item)]
        used.update(keys)
        if not keys:
            left.append(finding)
    for i, entry in enumerate(entries):
        path, item = entry.get("path", "?"), entry.get("item", "?")

        def wrong(message, path=path, item=item):
            left.append(Finding("allowlist", ALLOWLIST, None, item, f"{path} `{item}`: {message}"))

        if not entry.get("reason"):
            wrong("has no reason")
        if not (ISSUE.fullmatch(entry.get("issue", "")) or re.fullmatch(r"OXI-ISSUE-\d+", entry.get("issue", ""))):
            wrong("cites no issue of github.com/yasuomaidana/oxipix")
        if item not in functions_of.get(path, ()):
            wrong("is not in the code any more; remove the entry")
        elif i not in used and not entry.get("unseen"):
            wrong("needs no exception any more; remove the entry")
        elif i in used and entry.get("unseen"):
            wrong("is seen by the check; remove `unseen`")
    return left


def issue_problem(issue):
    """What is wrong with a cited issue, or None. Without an answer from GitHub nothing is."""
    match = ISSUE.fullmatch(issue)
    if not match:
        return f"{issue or 'an entry'} is not an issue yet; open it in oxipix"
    url = f"https://api.github.com/repos/yasuomaidana/oxipix/issues/{match.group(1)}"
    headers = {"User-Agent": "oxipix-usage-check"}
    if token := os.environ.get("GITHUB_TOKEN"):
        headers["Authorization"] = f"Bearer {token}"
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=20) as response:
            answer = json.load(response)
    except urllib.error.HTTPError as error:
        if error.code in (404, 410):
            return f"{issue} does not exist"
        print(f"note: could not check {issue}: {error}", file=sys.stderr)
        return None
    except OSError as error:
        print(f"note: could not check {issue}: {error}", file=sys.stderr)
        return None
    if answer.get("state") != "open" or "pull_request" in answer:
        return f"{issue} is not an open issue; use what it brought"
    return None


def check_issues(entries, known):
    """`(errors, warnings)` for the cited issues that are not open. Entries in `known` only give warnings."""
    problems = {issue: issue_problem(issue) for issue in sorted({entry.get("issue", "") for entry in entries})}
    errors, warnings = [], []
    for issue, problem in problems.items():
        if problem:
            is_new = any(entry.get("issue", "") == issue and entry not in known for entry in entries)
            (errors if is_new else warnings).append(Finding("allowlist", ALLOWLIST, None, "", problem))
    return errors, warnings


def entries_at(root, commit):
    """The allowlist as it was at a commit; empty when it did not exist."""
    git = ["git", "-C", str(root)]
    subprocess.run([*git, "rev-parse", "--verify", "--quiet", f"{commit}^{{commit}}"], check=True, capture_output=True)
    shown = subprocess.run([*git, "show", f"{commit}:{ALLOWLIST}"], capture_output=True, text=True)
    return tomllib.loads(shown.stdout).get("allow", []) if shown.returncode == 0 else []


def check_packages(metadata):
    members = set(metadata["workspace_members"])
    for package in metadata["packages"]:
        if package["id"] in members:
            for dependency in package["dependencies"]:
                if re.fullmatch(r"(imageproc|opencv)([-_].*)?", dependency["name"]):
                    message = f"`{package['name']}` depends on `{dependency['name']}`"
                    yield Finding("dependency", "", None, package["name"], message)
        origin = f"{package.get('repository') or ''} {package.get('source') or ''}"
        if re.search(r"github\.com[/:]cool-japan/", origin, re.IGNORECASE):
            message = f"`{package['name']}` {package['version']} comes from {origin.split()[0]}"
            yield Finding("cool-japan", "", None, package["name"], message)


def load_metadata(root, source):
    if source == "none":
        return None
    if source:
        return json.loads(pathlib.Path(source).read_text(encoding="utf-8"))
    command = ["cargo", "metadata", "--locked", "--format-version", "1", "--all-features"]
    return json.loads(subprocess.run(command, cwd=root, capture_output=True, text=True, check=True).stdout)


def main():
    parser = argparse.ArgumentParser(description="Fails when docula processes pictures without oxipix.")
    parser.add_argument("--root", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parent.parent)
    parser.add_argument("--metadata")
    parser.add_argument("--check-issues", action="store_true")
    parser.add_argument("--base")
    options = parser.parse_args()

    findings, functions_of = [], {}
    for file in library_files(options.root):
        path = file.relative_to(options.root).as_posix()
        found, functions_of[path] = check_source(path, file.read_text(encoding="utf-8"))
        findings += found
    if not functions_of:
        sys.exit(f"error: no Rust source under {options.root}")

    allowlist = options.root / ALLOWLIST
    entries = tomllib.loads(allowlist.read_text(encoding="utf-8")).get("allow", []) if allowlist.exists() else []
    findings = apply_allowlist(entries, findings, functions_of)
    if options.check_issues:
        known = entries_at(options.root, options.base) if options.base else entries
        errors, warnings = check_issues(entries, known)
        findings += errors
        for warning in warnings:
            # GitHub shows this line on the pull request.
            print(f"::warning file={ALLOWLIST}::{warning.message}")
    if metadata := load_metadata(options.root, options.metadata):
        findings += check_packages(metadata)

    for finding in findings:
        print(finding)
    if findings:
        print(f"\n{len(findings)} problem(s). Use oxipix, or implement what is missing there:")
        print(".agents/skills/oxipix-enforcer/SKILL.md")
        sys.exit(1)
    print(f"ok: {len(functions_of)} files, {len(entries)} places wait for oxipix")


if __name__ == "__main__":
    main()
