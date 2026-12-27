//! Bounds the work a file can ask for. A few bytes of PDF can name a form that is drawn a million times, a map with
//! four thousand million codes or a stream that unpacks to a gigabyte.

use lopdf::{Document, Object, Stream};

/// Units that every file may use, however small it is. This is about 1000 pages of plain text.
const BASE: usize = 4_000_000;
/// Units for each byte of the packed streams that are no pictures. Content seldom unpacks to more than ten times.
const PER_BYTE: usize = 16;

/// A stream may have this many words and brackets, and more for each of its packed bytes. The parser takes up to half
/// a kilobyte of memory for each, before anything can be done with them.
const TOKENS: usize = 300_000;
const TOKENS_PER_BYTE: usize = 4;

/// The work that may still be done for a document. One unit is a byte to unpack and parse, an operator or an entry
/// of a table to follow; a character counts for more.
#[derive(Debug)]
pub(super) struct Budget {
    left: usize,
}

impl Budget {
    pub fn of(doc: &Document) -> Self {
        let streams = doc.objects.values().filter_map(|o| o.as_stream().ok());
        let is_picture = |stream: &&Stream| {
            let subtype = stream.dict.get(b"Subtype").and_then(Object::as_name);
            matches!(subtype, Ok(b"Image"))
        };
        let bytes: usize = streams
            .filter(|stream| !is_picture(stream))
            .map(|stream| stream.content.len())
            .sum();
        Self {
            left: BASE.saturating_add(bytes.saturating_mul(PER_BYTE)),
        }
    }

    /// Takes `units`. If there are not so many left, takes them all and gives `false`: the work must not be done.
    pub fn spend(&mut self, units: usize) -> bool {
        let rest = self.left.checked_sub(units);
        self.left = rest.unwrap_or(0);
        rest.is_some()
    }

    /// Whether content that was `packed` in so many bytes can be parsed with a reasonable amount of memory.
    pub fn can_parse(content: &[u8], packed: usize) -> bool {
        let is_gap = |byte: u8| byte.is_ascii_whitespace() || byte == 0;
        let mut follows_gap = true;
        let tokens = content.iter().filter(|byte| {
            let is_token = (follows_gap && !is_gap(**byte)) || b"[<(/".contains(byte);
            follows_gap = is_gap(**byte);
            is_token
        });
        tokens.count() <= TOKENS.saturating_add(packed.saturating_mul(TOKENS_PER_BYTE))
    }

    /// The content of a stream, `None` if it cannot be unpacked or is too large.
    pub fn unpack(&mut self, stream: &Stream) -> Option<Vec<u8>> {
        let data = stream.decompressed_content_with_limit(self.left);
        if let Err(lopdf::Error::Decompress(lopdf::DecompressError::MemoryLimitExceeded {
            ..
        })) = data
        {
            // It was unpacked up to the limit.
            self.left = 0;
        }
        data.ok().filter(|data| self.spend(data.len()))
    }
}
