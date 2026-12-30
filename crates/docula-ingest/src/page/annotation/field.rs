//! The fields of a form. An entry that a field does not have comes from the field above it (`/Parent`).

use super::super::lookup::{Ancestry, value};
use super::super::reader::PageReader;
use super::super::text::Run;
use super::appearance::{Appearance, normal};
use super::evidence::{Drawing, Evidence, Note, UNREAD, has_text, letters};
use super::place::Place;
use super::strings::{BYTE_COST, decode};
use super::{Annotation, Shared};
use docula_core::Doubt;
use lopdf::{Dictionary, Document, Object};

/// Bits of `/Ff`.
const MULTILINE: i64 = 1 << 12;
const PASSWORD: i64 = 1 << 13;
const PUSH_BUTTON: i64 = 1 << 16;
const COMBO: i64 = 1 << 17;

/// So many bytes can be searched for the work of one unit.
const BYTES_SEARCHED_PER_UNIT: usize = 64;

/// How a check box or radio button is given that is on, and one that is off.
const ON: &str = "\u{2612}";
const OFF: &str = "\u{2610}";

impl<'a> PageReader<'_, 'a> {
    pub(super) fn read_field(
        &mut self,
        annotation: &Annotation<'a>,
        shared: &Shared<'a>,
    ) -> Vec<Note> {
        let doc = self.known.doc;
        let field = Ancestry::above(doc, annotation.entries);
        if field.is_cut_off() {
            // A field further up can say that the value is a password.
            return vec![Note::unread(annotation.place).undrawn()];
        }
        let place = self.field_place(annotation, &field, shared);
        let attribute = |key: &[u8]| field.attribute(doc, key);
        let flags = attribute(b"Ff").and_then(|flags| flags.as_i64().ok());
        let flags = flags.unwrap_or(0);
        let kind = attribute(b"FT").and_then(|kind| kind.as_name().ok());
        match kind {
            // Its label is not a value.
            Some(b"Btn") if flags & PUSH_BUTTON != 0 => Vec::new(),
            Some(b"Btn") => self.read_box(annotation, attribute(b"V"), shared),
            Some(b"Tx") | None if flags & PASSWORD != 0 => {
                self.read_secret(annotation, attribute(b"V"), shared)
            }
            Some(b"Ch") => {
                let is_list = flags & COMBO == 0;
                self.read_choice(annotation, &field, is_list, shared)
            }
            _ => {
                // The value of a signature is no text.
                let value = attribute(b"V").filter(|_| kind != Some(b"Sig"));
                let is_rich_only = value.is_none() && field.attribute(doc, b"RV").is_some();
                let stated = value.and_then(|value| self.stated_text(value));
                let drawing = self.draw_appearance(annotation, shared);
                let is_unread = is_rich_only && drawing.is_none();
                let has_picture = drawing.as_ref().is_some_and(|drawing| drawing.has_picture);
                let evidence = Evidence {
                    stated: stated.or_else(|| is_unread.then(|| UNREAD.to_string())),
                    is_single_line: flags & MULTILINE == 0,
                    is_redrawn: shared.is_redrawn && kind != Some(b"Sig"),
                    place,
                };
                let mut notes = evidence.compare(drawing);
                let is_unread = has_picture && kind != Some(b"Sig");
                notes.extend(is_unread.then(|| Note::unread(annotation.place)));
                notes
            }
        }
    }

    /// The place for the text of a field, whose style can come from above it or from the form.
    fn field_place(
        &self,
        annotation: &Annotation<'a>,
        field: &Ancestry<'a>,
        shared: &Shared<'a>,
    ) -> Place {
        let styles = field.nodes().chain(shared.form);
        annotation.place.sized(self.known.doc, styles)
    }

    /// A password is never given. That there is one is marked as text that was not read.
    fn read_secret(
        &mut self,
        annotation: &Annotation<'a>,
        value: Option<&Object>,
        shared: &Shared<'a>,
    ) -> Vec<Note> {
        let stated = value.and_then(|value| self.stated_text(value));
        let drawing = self.draw_appearance(annotation, shared);
        let is_filled = stated.is_some_and(|text| has_text(&text))
            || drawing.is_some_and(|drawing| !drawing.runs.is_empty() || !drawing.is_complete);
        let unread = is_filled.then(|| Note::unread(annotation.place).undrawn());
        unread.into_iter().collect()
    }

    /// A field with a list of options. One that shows several of them at once marks those that are chosen by their
    /// colour, so only the value tells which they are.
    fn read_choice(
        &mut self,
        annotation: &Annotation<'a>,
        field: &Ancestry<'a>,
        is_list: bool,
        shared: &Shared<'a>,
    ) -> Vec<Note> {
        let doc = self.known.doc;
        let chosen = field.attribute(doc, b"V");
        let options = field.attribute(doc, b"Opt");
        let options = options.and_then(|options| options.as_array().ok());
        let options = options.map_or(&[][..], Vec::as_slice);
        let stated = chosen.and_then(|chosen| self.chosen_text(chosen, options));
        let drawing = self.draw_appearance(annotation, shared);
        let place = self.field_place(annotation, field, shared);
        let evidence = |stated| Evidence {
            stated,
            is_single_line: !is_list,
            is_redrawn: shared.is_redrawn,
            place,
        };
        if !is_list {
            return evidence(stated).compare(drawing);
        }
        let Some(text) = stated.filter(|text| has_text(text)) else {
            // `/I` holds the places of the chosen options.
            let places = field.attribute(doc, b"I").and_then(|i| i.as_array().ok());
            let is_unread = places.is_some_and(|places| !places.is_empty())
                || drawing.is_some_and(|drawing| !drawing.is_complete);
            let unread = is_unread.then(|| Note::unread(annotation.place).undrawn());
            return unread.into_iter().collect();
        };
        let is_shown = drawing.is_none_or(|drawing| {
            let shown = letters(drawing.runs.iter().map(|run| run.text.as_str()));
            let is_blank = shown.is_empty() && shared.is_redrawn;
            let work = text.lines().count().saturating_mul(shown.len()) / BYTES_SEARCHED_PER_UNIT;
            is_blank
                || self.can_do(work) && text.lines().all(|line| shown.contains(&letters([line])))
        });
        let notes = evidence(Some(text)).compare(None).into_iter();
        notes
            .map(|note| note.in_doubt(!is_shown, Doubt::DisputedValue))
            .collect()
    }

    /// The text of the chosen options, one in each line. An option can have a name in the file and another text on
    /// the page.
    fn chosen_text(&mut self, chosen: &Object, options: &[Object]) -> Option<String> {
        let single = std::slice::from_ref(chosen);
        let chosen = chosen.as_array().map_or(single, Vec::as_slice);
        let mut lines = Vec::new();
        for name in chosen {
            let doc = self.known.doc;
            // The name can be written in another encoding than the option.
            let names = options.iter().filter_map(|option| option_name(doc, option));
            let length = names.clone().map(|(name, _)| 1 + BYTE_COST * name.len());
            if !self.can_do(options.len() + length.sum::<usize>()) {
                return Some(UNREAD.to_string());
            }
            let name = doc.dereference(name).map_or(name, |(_, name)| name);
            let chosen = name.as_str().ok().map(decode);
            let text = names.clone().find_map(|(name, text)| {
                text.filter(|_| {
                    chosen
                        .as_ref()
                        .is_some_and(|chosen| *chosen == decode(name))
                })
            });
            lines.extend(self.stated_text(text.unwrap_or(name)));
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// A check box or radio button. Its sign can be a drawing or a character of any font, so it is given as one and
    /// the same sign.
    fn read_box(
        &mut self,
        annotation: &Annotation<'a>,
        value: Option<&Object>,
        shared: &Shared<'a>,
    ) -> Vec<Note> {
        let doc = self.known.doc;
        let state = BoxState::of(doc, annotation.entries, value);
        let appearance = Appearance::of(doc, annotation.entries);
        let is_drawn = !matches!(appearance, Appearance::Missing);
        let has_sign = matches!(appearance, Appearance::Drawn(_));
        let drawing = self.draw_state(&appearance, annotation, shared);
        let drawing = drawing.unwrap_or(Drawing::blank());

        // Only an appearance that is on and shows something, or one the viewer makes, is certain.
        let is_doubtful =
            state.is_disputed || (state.is_on && is_drawn && !has_sign) || !drawing.is_complete;
        let sign = Run::of_text(
            if state.is_on { ON } else { OFF },
            annotation.place.middle(),
        );
        let sign = Note::shown(sign).in_doubt(is_doubtful, Doubt::DisputedValue);
        let is_in_picture = !is_doubtful && (has_sign || !state.is_on);
        let sign = if is_in_picture { sign } else { sign.undrawn() };
        // Some appearances have the label of the box too.
        let label = drawing.runs.into_iter().filter(|run| run.characters > 1);
        std::iter::once(sign)
            .chain(label.map(Note::shown))
            .collect()
    }
}

/// The name of an option that has one beside its text, and the text.
fn option_name<'d>(
    doc: &'d Document,
    option: &'d Object,
) -> Option<(&'d [u8], Option<&'d Object>)> {
    let option = doc.dereference(option).ok()?.1.as_array().ok()?;
    Some((option.first()?.as_str().ok()?, option.get(1)))
}

struct BoxState {
    is_on: bool,
    /// The value of the field does not fit to what the box shows.
    is_disputed: bool,
}

impl BoxState {
    /// `/AS` names the state that is shown, and `value` is the name of the button of its group that is on.
    fn of(doc: &Document, entries: &Dictionary, field: Option<&Object>) -> Self {
        const OFF_STATE: &[u8] = b"Off";
        let shown = value(doc, entries, b"AS").and_then(|state| state.as_name().ok());
        let stated = field.and_then(|state| state.as_name().or_else(|_| state.as_str()).ok());
        let states = normal(doc, entries).and_then(|states| doc.dereference(states).ok());
        let states = states.and_then(|(_, states)| states.as_dict().ok());
        let is_stated = stated.map(|stated| {
            let is_own = match (states, shown) {
                (Some(states), _) if states.iter().any(|(name, _)| name != OFF_STATE) => {
                    states.has(stated)
                }
                (_, Some(shown)) if shown != OFF_STATE => shown == stated,
                _ => true,
            };
            stated != OFF_STATE && is_own
        });
        let is_shown = shown.map(|shown| shown != OFF_STATE);
        // Without `/AS` a viewer can show any of the states.
        let is_unclear = is_shown.is_none() && states.is_some() && is_stated == Some(true);
        let is_always_drawn = is_shown.is_none() && is_stated.is_none() && states.is_none();
        Self {
            is_on: is_shown.or(is_stated).unwrap_or(false),
            is_disputed: is_unclear
                || (is_always_drawn && normal(doc, entries).is_some())
                || matches!((is_shown, is_stated), (Some(shown), Some(stated)) if shown != stated),
        }
    }
}
