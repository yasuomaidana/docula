//! Loads the objects of a PDF. Many of them can be packed in object streams, and a few kilobytes of those can unpack to
//! gigabytes. `lopdf` can limit each stream, but not their sum, and it leaves out a stream above the limit without an
//! error. So it leaves them packed here, and this module unpacks them.

use crate::error::IngestError;
use lopdf::xref::XrefEntry;
use lopdf::{Dictionary, Document, LoadOptions, Object, ObjectId, ObjectStream, Stream};
use std::collections::BTreeMap;

/// More bytes that may be unpacked for each packed one. Ordinary files have 4 to 8.
const PER_BYTE: usize = 16;
/// Words and brackets: the parser takes up to a few hundred bytes of memory for each. Ordinary files have one or two
/// for each packed byte, and one in three to four unpacked ones.
const WORDS_PER_BYTE: usize = 4;
const BYTES_PER_WORD: usize = 12;

/// `lopdf` does not unpack a stream of this type.
const PACKED: &[u8] = b"DoculaPackedObjects";

/// Loads a file whose object streams unpack to at most `max_unpacked` bytes, and 16 more for each packed byte.
pub(crate) fn load(bytes: &[u8], max_unpacked: usize) -> Result<Document, IngestError> {
    let options = LoadOptions {
        filter: Some(keep_packed),
        // For the cross-reference table, and object streams that `lopdf` needs before it can call the filter.
        max_decompressed_size: Some(allowed(max_unpacked, bytes.len(), PER_BYTE)),
        ..Default::default()
    };
    let mut doc = Document::load_mem_with_options(bytes, options)
        .map_err(|e| IngestError::ParseError(format!("Failed to load PDF memory stream: {e}")))?;
    unpack_objects(&mut doc, max_unpacked)?;
    Ok(doc)
}

fn allowed(base: usize, packed: usize, per_byte: usize) -> usize {
    base.saturating_add(packed.saturating_mul(per_byte))
}

/// Gives object streams another type. `lopdf` asks for each object whether to keep it, and uses only that of the
/// result.
fn keep_packed(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
    if let Ok(stream) = object.as_stream_mut()
        && stream.dict.has_type(b"ObjStm")
    {
        stream.dict.set("Type", Object::Name(PACKED.to_vec()));
    }
    Some((id, Object::Null))
}

/// What may still be unpacked.
struct Allowance {
    max_unpacked: usize,
    bytes: usize,
    words: usize,
}

impl Allowance {
    fn too_large(&self) -> IngestError {
        IngestError::UnpacksTooLarge {
            max_unpacked: self.max_unpacked,
        }
    }

    fn spend(&mut self, data: &[u8]) -> Result<(), IngestError> {
        let left = self.bytes.checked_sub(data.len());
        let words_left = self.words.checked_sub(count_words(data));
        let (Some(bytes), Some(words)) = (left, words_left) else {
            return Err(self.too_large());
        };
        (self.bytes, self.words) = (bytes, words);
        Ok(())
    }
}

/// Words and opening brackets, about as many as the parser makes objects.
pub(crate) fn count_words(data: &[u8]) -> usize {
    let is_gap = |byte: u8| byte.is_ascii_whitespace() || byte == 0;
    let mut follows_gap = true;
    let words = data.iter().filter(|byte| {
        let is_word = (follows_gap && !is_gap(**byte)) || b"[<(/".contains(byte);
        follows_gap = is_gap(**byte);
        is_word
    });
    words.count()
}

/// Adds the objects in object streams to the document. One that is there already is newer and stays.
fn unpack_objects(doc: &mut Document, max_unpacked: usize) -> Result<(), IngestError> {
    // `lopdf` has unpacked those of an encrypted file and left their type; they are only counted and checked here.
    let streams = || {
        let objects = doc.objects.iter();
        let streams = objects.filter_map(|(id, object)| Some((id.0, object.as_stream().ok()?)));
        streams
            .filter(|(_, stream)| stream.dict.has_type(PACKED) || stream.dict.has_type(b"ObjStm"))
    };
    let packed = streams().map(|(_, stream)| stream.content.len()).sum();
    let mut allowance = Allowance {
        max_unpacked,
        bytes: allowed(max_unpacked, packed, PER_BYTE),
        words: allowed(max_unpacked / BYTES_PER_WORD, packed, WORDS_PER_BYTE),
    };
    // An old copy of an object can be in another stream than the one the table names.
    let containers: BTreeMap<u32, u32> = doc
        .reference_table
        .entries
        .iter()
        .filter_map(|(&number, entry)| match entry {
            XrefEntry::Compressed { container, .. } => Some((number, *container)),
            _ => None,
        })
        .collect();
    let mut unpacked = BTreeMap::new();
    for (container, stream) in streams() {
        for ((number, generation), object) in unpack(container, stream, &mut allowance)? {
            if containers
                .get(&number)
                .is_none_or(|named| *named == container)
            {
                unpacked.insert((number, generation), object);
            }
        }
    }
    for (id, object) in unpacked {
        doc.objects.entry(id).or_insert(object);
    }
    Ok(())
}

/// The objects in an object stream.
fn unpack(
    container: u32,
    stream: &Stream,
    allowance: &mut Allowance,
) -> Result<Vec<(ObjectId, Object)>, IngestError> {
    let broken = || IngestError::ParseError(format!("PDF object stream {container} is broken"));
    let data = match stream.decompressed_content_with_limit(allowance.bytes) {
        Ok(data) => data,
        Err(lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded { .. })) => {
            return Err(allowance.too_large());
        }
        Err(_) => return Err(broken()),
    };
    let first = stream.dict.get(b"First").and_then(Object::as_i64);
    let first = first.ok().and_then(|first| usize::try_from(first).ok());
    let (index, data) = first
        .and_then(|first| data.split_at_checked(first))
        .ok_or_else(broken)?;
    allowance.spend(index)?;
    let numbers: Vec<Option<usize>> = String::from_utf8_lossy(index)
        .split_whitespace()
        .map(|number| number.parse().ok())
        .collect();
    let mut places: Vec<(u32, usize)> = numbers
        .as_chunks()
        .0
        .iter()
        .filter_map(|&[number, start]| Some((u32::try_from(number?).ok()?, start?)))
        .collect();
    places.sort_by_key(|(_, start)| *start);

    let mut objects = Vec::with_capacity(places.len());
    // Each object ends where the next one starts. Without that, many entries of the index could name one long list.
    let (mut end, mut next) = (data.len(), data.len());
    for &(number, start) in places.iter().rev() {
        if start < next {
            (end, next) = (next, start);
        }
        // Data that ends too early was cut off; `lopdf` unpacks what there is.
        let object = data.get(start..end).filter(|object| !object.is_empty());
        let object = object.ok_or_else(broken)?;
        allowance.spend(object)?;
        objects.extend(parse(number, object));
    }
    Ok(objects)
}

/// Parses one object, by way of an object stream that holds nothing else.
fn parse(number: u32, object: &[u8]) -> Option<(ObjectId, Object)> {
    let index = format!("{number} 0 ");
    let mut entries = Dictionary::new();
    entries.set("N", 1);
    entries.set("First", index.len() as i64);
    let stream = Stream::new(entries, [index.as_bytes(), object].concat());
    ObjectStream::new(&stream).ok()?.objects.into_iter().next()
}
