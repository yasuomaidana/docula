//! The parts of an office file: their order, and those that are not read.

use super::text::{Mark, Marks, note, odf_marks, read_page};
use super::xml::{OfficeXml, Piece};
use super::zipio::{OfficeArchive, read_entry, xml_entry_names};
use crate::error::IngestError;
use docula_core::Doubt;
use quick_xml::events::BytesStart;
use std::collections::HashMap;

/// A sheet or slide.
pub(crate) struct Part {
    /// The name of a sheet.
    pub name: Option<String>,
    pub path: String,
}

/// The sheets or slides in the order in which people see them. `folder` is the first folder of the file, `list` the part
/// in it that names them in elements called `item`. Without that part they are taken by the numbers in their names, which
/// begin with `prefix`.
pub(crate) fn ordered_parts(
    archive: &mut OfficeArchive<'_>,
    [folder, list, item, prefix]: [&str; 4],
) -> Result<Vec<Part>, IngestError> {
    let list_path = format!("{folder}/{list}.xml");
    if archive.index_for_name(&list_path).is_none() {
        let mut paths = xml_entry_names(archive, &format!("{folder}/{prefix}"))?;
        paths.sort_by_key(|path| number_in(path));
        let parts = paths.into_iter().map(|path| Part { name: None, path });
        return Ok(parts.collect());
    }
    let paths = linked_paths(archive, folder, &format!("{folder}/_rels/{list}.xml.rels"))?;
    let xml = read_entry(archive, &list_path, folder)?;
    let mut xml = OfficeXml::new(&xml, &list_path);
    let mut parts = Vec::new();
    while let Some(piece) = xml.next()? {
        let Piece::Open(element) = piece else {
            continue;
        };
        if element.local_name().as_ref() == item {
            let link = link_of(&xml, &element)?;
            let path = paths.get(&link).cloned();
            parts.push(Part {
                name: xml.attribute(&element, "name")?,
                path: path.ok_or_else(|| xml.fault(format!("nothing is linked as {link}")))?,
            });
        }
    }
    Ok(parts)
}

/// The attribute `id` with a prefix, usually `r:id`. Slides have another `id` without one.
fn link_of(xml: &OfficeXml<'_>, element: &BytesStart<'_>) -> Result<String, IngestError> {
    let mut keys = element.attributes().flatten().map(|a| a.key);
    let key = keys.find(|key| key.prefix().is_some() && key.local_name().as_ref() == "id");
    let link = key.map(|key| xml.attribute(element, key.as_ref()));
    let link = link.transpose()?.flatten();
    link.ok_or_else(|| xml.fault("a sheet or slide has no link"))
}

/// The paths of the parts that the list links to, by the names of the links.
fn linked_paths(
    archive: &mut OfficeArchive<'_>,
    folder: &str,
    part: &str,
) -> Result<HashMap<String, String>, IngestError> {
    let xml = read_entry(archive, part, folder)?;
    let mut xml = OfficeXml::new(&xml, part);
    let mut paths = HashMap::new();
    while let Some(piece) = xml.next()? {
        if let Piece::Open(element) = piece
            && let Some(id) = xml.attribute(&element, "Id")?
            && let Some(target) = xml.attribute(&element, "Target")?
        {
            let path = match target.strip_prefix('/') {
                Some(path) => path.to_string(),
                None => format!("{folder}/{target}"),
            };
            paths.insert(id, path);
        }
    }
    Ok(paths)
}

/// The number at the end of a file name: 3 for `ppt/slides/slide3.xml`.
fn number_in(path: &str) -> usize {
    let digits = path.trim_end_matches(".xml");
    let name = digits.trim_end_matches(|c: char| c.is_ascii_digit());
    digits[name.len()..].parse().unwrap_or(0)
}

/// What the parts whose names begin with `prefixes` hold: text, pictures or both. They are not read.
pub(crate) fn unread_parts(
    archive: &mut OfficeArchive<'_>,
    prefixes: &[&str],
    marks: Marks,
) -> Result<Vec<Doubt>, IngestError> {
    let mut unread = Vec::new();
    for prefix in prefixes {
        for path in xml_entry_names(archive, prefix)? {
            let page = read_page(&read_entry(archive, &path, "file")?, &path, marks)?;
            if page.lines().iter().any(|line| !is_page_number(line)) {
                note(&mut unread, Doubt::UnreadPart);
            }
            page.unread
                .into_iter()
                .for_each(|doubt| note(&mut unread, doubt));
        }
    }
    Ok(unread)
}

/// The elements of the headers and footers in the `styles.xml` of texts and sheets. No other text is there. Every sheet of
/// LibreOffice has its name and "Page 1" in them; these fields are left out.
pub(crate) fn odf_header_marks(element: &BytesStart<'_>) -> Mark {
    match element.name().as_ref() {
        "text:page-number" | "text:page-count" | "text:sheet-name" => Mark::Skip(None),
        name if name.starts_with("style:header") || name.starts_with("style:footer") => {
            let display = element.try_get_attribute("style:display").ok().flatten();
            match display.is_some_and(|value| &*value.value == "false") {
                true => Mark::Skip(None),
                false => Mark::Other,
            }
        }
        _ => odf_marks(element),
    }
}

/// Whether a line of a header or footer says "Page" and nothing else, beside the number. Zeros stand for the date and the time.
pub(crate) fn is_page_number(line: &str) -> bool {
    const PAGE: [&str; 6] = ["Page", "of", "Página", "de", "Pagina", "Seite"];
    let line = line.replace("00/00/0000", "").replace("00:00:00", "");
    let mut words = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.all(|word| PAGE.contains(&word))
}
