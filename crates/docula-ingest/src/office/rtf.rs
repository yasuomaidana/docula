//! Reads the text of Rich Text Format files.

use super::text::note;
use crate::error::IngestError;
use docula_core::Doubt;
use encoding_rs::Encoding;
use std::collections::HashMap;
use std::iter::Peekable;
use std::str::CharIndices;

/// The text of a file, and what of it was not read.
#[derive(Default)]
pub(crate) struct RtfText {
    pub text: String,
    pub unread: Vec<Doubt>,
}

/// Where the text of a group goes.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Body,
    /// Settings, which nobody sees.
    Nowhere,
    /// Settings, with the character sets of the fonts.
    Fonts,
    /// Text that is not read. The cause is noted when there is some.
    Unread(Doubt),
}

/// What holds until the group ends.
#[derive(Clone, Copy)]
struct Group {
    target: Target,
    font: i32,
    /// How many characters after `\u` old programs show instead of it.
    substitutes: usize,
    /// Text that somebody deleted, while the changes are still marked.
    is_deleted: bool,
}

enum Token<'a> {
    Open,
    Close,
    Word(&'a str, Option<i32>),
    /// `\'e9`; `None` when no two hexadecimal digits follow.
    Byte(Option<u8>),
    Char(char),
}

struct Tokens<'a> {
    rtf: &'a str,
    chars: Peekable<CharIndices<'a>>,
}

impl<'a> Tokens<'a> {
    fn new(rtf: &'a str) -> Self {
        let chars = rtf.char_indices().peekable();
        Self { rtf, chars }
    }

    /// Takes the characters for which `is_part` holds.
    fn take_run(&mut self, is_part: fn(char) -> bool) -> &'a str {
        let start = self.place();
        while self.chars.next_if(|&(_, c)| is_part(c)).is_some() {}
        &self.rtf[start..self.place()]
    }

    fn place(&mut self) -> usize {
        self.chars.peek().map_or(self.rtf.len(), |&(at, _)| at)
    }

    /// Leaves out `count` bytes. `None` when there are fewer.
    fn skip_bytes(&mut self, count: usize) -> Option<()> {
        let rest = self.place().checked_add(count)?;
        self.rtf.get(rest..)?;
        while self.place() < rest {
            self.chars.next();
        }
        Some(())
    }

    fn control(&mut self) -> Token<'a> {
        let word = self.take_run(|c| c.is_ascii_alphabetic());
        if !word.is_empty() {
            let start = self.place();
            self.chars.next_if(|&(_, c)| c == '-');
            self.take_run(|c| c.is_ascii_digit());
            let number = self.rtf[start..self.place()].parse().ok();
            self.chars.next_if(|&(_, c)| c == ' ');
            return Token::Word(word, number);
        }
        match self.chars.next().map(|(_, sign)| sign) {
            Some('\'') => {
                let start = self.place();
                let digits = self.rtf.get(start..start + 2);
                let byte = digits.and_then(|digits| u8::from_str_radix(digits, 16).ok());
                if byte.is_some() {
                    self.chars.nth(1);
                }
                Token::Byte(byte)
            }
            Some('*') => Token::Word("*", None),
            Some('~') => Token::Char('\u{A0}'),
            Some('_') => Token::Char('-'),
            Some('\r' | '\n') => Token::Word("par", None),
            Some(sign @ ('\\' | '{' | '}')) => Token::Char(sign),
            // `\-`, a place where the word may be divided, and signs for an index
            _ => Token::Word("", None),
        }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            return Some(match self.chars.next()?.1 {
                '{' => Token::Open,
                '}' => Token::Close,
                '\\' => self.control(),
                '\r' | '\n' | '\0' => continue,
                other => Token::Char(other),
            });
        }
    }
}

struct RtfReader {
    group: Group,
    outer: Vec<Group>,
    default_font: i32,
    /// The character sets of the fonts, by their numbers.
    charsets: HashMap<i32, i32>,
    /// What the file says for fonts without a character set of their own.
    code_page: Option<&'static Encoding>,
    /// Codes that may be parts of one character, with their font.
    bytes: Vec<u8>,
    /// The first half of a character that `\u` gives in two.
    half: Option<u16>,
    /// The characters still to be left out after `\u`.
    to_skip: usize,
    read: RtfText,
}

/// Reads the text of `rtf`. Header, footer, notes, comments and pictures are named and not read.
pub(crate) fn read_rtf(rtf: &str) -> Result<RtfText, IngestError> {
    let fault = |cause: &str| IngestError::OfficeFormat(format!("The RTF is broken: {cause}"));
    if !rtf.trim_start().starts_with(r"{\rtf") {
        return Err(fault(r"it does not begin with {\rtf"));
    }
    let mut reader = RtfReader {
        group: Group {
            target: Target::Body,
            font: 0,
            substitutes: 1,
            is_deleted: false,
        },
        outer: Vec::new(),
        default_font: 0,
        charsets: HashMap::new(),
        code_page: Some(encoding_rs::WINDOWS_1252),
        bytes: Vec::new(),
        half: None,
        to_skip: 0,
        read: RtfText::default(),
    };
    let mut tokens = Tokens::new(rtf);
    while let Some(token) = tokens.next() {
        if let Token::Word("bin", Some(count)) = token {
            let skipped = usize::try_from(count).ok();
            let skipped = skipped.and_then(|count| tokens.skip_bytes(count));
            skipped.ok_or_else(|| fault("a picture is cut off"))?;
            continue;
        }
        reader.take(token);
        if reader.outer.is_empty() {
            return Ok(reader.read);
        }
    }
    Err(fault("it ends before its last group"))
}

impl RtfReader {
    fn take(&mut self, token: Token<'_>) {
        if !matches!(token, Token::Byte(Some(_))) {
            self.end_bytes();
        }
        match token {
            Token::Open => {
                self.end_half();
                self.to_skip = 0;
                self.outer.push(self.group);
            }
            Token::Close => {
                self.end_half();
                self.to_skip = 0;
                if let Some(group) = self.outer.pop() {
                    self.group = group;
                }
            }
            Token::Word(word, number) => self.word(word, number),
            Token::Byte(_) | Token::Char(_) if self.to_skip > 0 => self.to_skip -= 1,
            Token::Byte(Some(byte)) => {
                self.end_half();
                self.bytes.push(byte);
            }
            Token::Byte(None) => self.push('\u{FFFD}'),
            Token::Char(character) => self.push(character),
        }
    }

    fn word(&mut self, word: &str, number: Option<i32>) {
        self.to_skip = 0;
        if let ("u", Some(number)) = (word, number) {
            return self.unicode(number);
        }
        if let Some(target) = target_of(word) {
            self.group.target = target;
        } else if let Some(character) = character_of(word) {
            self.push(character);
        } else {
            self.setting(word, number);
        }
    }

    fn setting(&mut self, word: &str, number: Option<i32>) {
        let is_on = number != Some(0);
        let number = number.unwrap_or(0);
        let is_font_list = self.group.target == Target::Fonts;
        match word {
            "f" => self.group.font = number,
            "deff" => (self.default_font, self.group.font) = (number, number),
            "plain" => {
                self.group.font = self.default_font;
                self.group.is_deleted = false;
            }
            "deleted" => self.group.is_deleted = is_on,
            // A check box or a list to choose from. The text of other fields is in the body.
            "fftype" if number > 0 => note(&mut self.read.unread, Doubt::UnreadPart),
            "uc" => self.group.substitutes = usize::try_from(number).unwrap_or(0),
            "fcharset" if is_font_list => {
                self.charsets.insert(self.group.font, number);
            }
            "ansicpg" => self.code_page = encoding_of(number),
            "mac" => self.code_page = Some(encoding_rs::MACINTOSH),
            "pc" | "pca" => self.code_page = None,
            _ => {}
        }
    }

    /// `\u8364`, one unit of UTF-16, which is negative from 32768 on.
    fn unicode(&mut self, number: i32) {
        self.to_skip = self.group.substitutes;
        let Ok(unit) = u16::try_from(number.rem_euclid(0x1_0000)) else {
            return;
        };
        if (0xDC00..0xE000).contains(&unit)
            && let Some(half) = self.half.take()
        {
            let character = char::decode_utf16([half, unit]).next();
            self.push(character.and_then(Result::ok).unwrap_or('\u{FFFD}'));
        } else if (0xD800..0xDC00).contains(&unit) {
            self.end_half();
            self.half = Some(unit);
        } else {
            let character = char::from_u32(unit.into()).unwrap_or('\u{FFFD}');
            // macOS writes line breaks as these separators
            let is_break = matches!(character, '\u{2028}' | '\u{2029}');
            self.push(if is_break { '\n' } else { character });
        }
    }

    fn end_half(&mut self) {
        if self.half.take().is_some() {
            self.push('\u{FFFD}');
        }
    }

    /// Turns the codes since the last text into characters.
    fn end_bytes(&mut self) {
        const SYMBOLS: i32 = 2;
        let bytes = std::mem::take(&mut self.bytes);
        if bytes.is_empty() {
            return;
        }
        let charset = self.charsets.get(&self.group.font).copied();
        let encoding = match charset {
            None | Some(1) => self.code_page,
            Some(charset) => code_page_of(charset).and_then(encoding_of),
        };
        match encoding {
            Some(encoding) => {
                let (text, _) = encoding.decode_without_bom_handling(&bytes);
                text.chars().for_each(|character| self.push(character));
            }
            // The bullet of lists. Other symbols are not known without the font.
            None => bytes.iter().for_each(|&byte| {
                let is_bullet = charset == Some(SYMBOLS) && byte == 0xB7;
                self.push(if is_bullet { '•' } else { '\u{FFFD}' });
            }),
        }
    }

    fn push(&mut self, character: char) {
        self.end_half();
        let target = match self.group.target {
            Target::Body if self.group.is_deleted => Target::Unread(Doubt::UnreadPart),
            target => target,
        };
        match target {
            Target::Body => self.read.text.push(character),
            Target::Unread(doubt) if !character.is_whitespace() => {
                note(&mut self.read.unread, doubt);
            }
            Target::Unread(_) | Target::Nowhere | Target::Fonts => {}
        }
    }
}

/// Where the text of the group goes after `word`.
fn target_of(word: &str) -> Option<Target> {
    Some(match word {
        "fonttbl" => Target::Fonts,
        "*" | "colortbl" | "stylesheet" | "info" | "filetbl" | "listtable" | "revtbl"
        | "fldinst" | "xe" | "tc" => Target::Nowhere,
        "pict" => Target::Unread(Doubt::UnreadPicture),
        "header" | "headerl" | "headerr" | "headerf" | "footer" | "footerl" | "footerr"
        | "footerf" | "footnote" | "annotation" | "shptxt" | "moMath" => {
            Target::Unread(Doubt::UnreadPart)
        }
        _ => return None,
    })
}

/// The character that a word stands for.
fn character_of(word: &str) -> Option<char> {
    Some(match word {
        "par" | "line" | "sect" | "page" | "column" | "row" | "nestrow" => '\n',
        "tab" | "cell" | "nestcell" => '\t',
        "emspace" | "enspace" | "qmspace" => ' ',
        "endash" => '–',
        "emdash" => '—',
        "bullet" => '•',
        "lquote" => '‘',
        "rquote" => '’',
        "ldblquote" => '“',
        "rdblquote" => '”',
        // The date and the time of printing, which the file does not hold
        "chdate" | "chtime" | "chdpl" | "chdpa" => '\u{FFFD}',
        _ => return None,
    })
}

/// The code page of a character set of Windows fonts.
fn code_page_of(charset: i32) -> Option<i32> {
    Some(match charset {
        0 => 1252,
        77 => 10000,
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        _ => return None,
    })
}

fn encoding_of(code_page: i32) -> Option<&'static Encoding> {
    let label = match code_page {
        874 => "windows-874".to_string(),
        932 => "shift_jis".to_string(),
        936 => "gbk".to_string(),
        949 => "euc-kr".to_string(),
        950 => "big5".to_string(),
        10000 => "macintosh".to_string(),
        65001 => "utf-8".to_string(),
        1250..=1258 => format!("windows-{code_page}"),
        _ => return None,
    };
    Encoding::for_label(label.as_bytes())
}
