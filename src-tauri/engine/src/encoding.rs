// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Reading text files in whatever encoding they came in, and writing them back the same way.
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

#[derive(Debug, Clone)]
pub struct Decoded {
    pub text: String,
    pub encoding: &'static Encoding,
    pub bom: bool,
    /// Nothing in the file said which encoding it is.
    pub guessed: bool,
}

/// `hint` finds an encoding named inside the file, such as `charset=`.
pub fn decode(bytes: &[u8], hint: impl Fn(&str) -> Option<String>) -> Decoded {
    if let Some((encoding, len)) = Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(&bytes[len..]);
        return Decoded { text: text.into_owned(), encoding, bom: true, guessed: false };
    }
    // UTF-16 without a mark: XML must start with "<", so every second byte is zero.
    if bytes.len() > 3 {
        let e = match bytes[..4] {
            [a, 0, b, 0] if a != 0 && b != 0 => Some(UTF_16LE),
            [0, a, 0, b] if a != 0 && b != 0 => Some(UTF_16BE),
            _ => None,
        };
        if let Some(encoding) = e {
            let (text, _) = encoding.decode_without_bom_handling(bytes);
            return Decoded { text: text.into_owned(), encoding, bom: false, guessed: false };
        }
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
    let named = hint(&head).and_then(|n| Encoding::for_label(n.trim().as_bytes()));
    if let Ok(s) = std::str::from_utf8(bytes) {
        // A file that calls itself Latin-1 but is pure ASCII is still Latin-1 when saved.
        let encoding = if s.is_ascii() { named.filter(|e| *e != UTF_16LE && *e != UTF_16BE).unwrap_or(UTF_8) } else { UTF_8 };
        return Decoded { text: s.into(), encoding, bom: false, guessed: false };
    }
    let named = named.filter(|e| *e != UTF_8);
    let encoding = named.unwrap_or_else(|| {
        let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
        d.feed(bytes, true);
        let e = d.guess(None, chardetng::Utf8Detection::Allow);
        if e == UTF_8 { WINDOWS_1252 } else { e }
    });
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    Decoded { text: text.into_owned(), encoding, bom: false, guessed: named.is_none() }
}

impl Decoded {
    /// Writes in the original encoding. `escape` writes characters that encoding lacks. Without
    /// it the whole file becomes UTF-8, and the second value says so.
    pub fn encode(&self, text: &str, escape: Option<fn(char) -> String>) -> (Vec<u8>, bool) {
        let utf16 = |to: fn(u16) -> [u8; 2]| {
            let mark = if self.bom { Some(0xFEFF) } else { None };
            mark.into_iter().chain(text.encode_utf16()).flat_map(to).collect::<Vec<u8>>()
        };
        if self.encoding == UTF_16LE {
            return (utf16(u16::to_le_bytes), false);
        }
        if self.encoding == UTF_16BE {
            return (utf16(u16::to_be_bytes), false);
        }
        if self.encoding == UTF_8 {
            return (self.utf8(text, self.bom), false);
        }
        let (out, _, lost) = self.encoding.encode(text);
        if !lost {
            return (out.into_owned(), false);
        }
        let Some(escape) = escape else {
            return (self.utf8(text, true), true);
        };
        let mut out = vec![];
        let mut buf = [0; 4];
        for c in text.chars() {
            let (b, _, lost) = self.encoding.encode(c.encode_utf8(&mut buf));
            if lost {
                out.extend(escape(c).bytes());
            } else {
                out.extend_from_slice(&b);
            }
        }
        (out, false)
    }
    fn utf8(&self, text: &str, bom: bool) -> Vec<u8> {
        let mut v = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
        v.extend_from_slice(text.as_bytes());
        v
    }
}

pub fn numeric_reference(c: char) -> String {
    format!("&#{};", c as u32)
}

/// The value after `name=` or `name:`, quoted or not.
pub fn named(head: &str, name: &str) -> Option<String> {
    let at = head.to_ascii_lowercase().find(name)? + name.len();
    let rest = head.get(at..)?.trim_start_matches([' ', '=', '"', '\'', ':']);
    let v: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    (!v.is_empty()).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_encoding_comes_back_byte_for_byte() {
        let s = "<a>Żółć déjà 日本</a>\r\n";
        let mut cases = vec![s.as_bytes().to_vec(), [b"\xEF\xBB\xBF", s.as_bytes()].concat()];
        for bom in [true, false] {
            let units = bom.then_some(0xFEFF).into_iter().chain(s.encode_utf16());
            cases.push(units.clone().flat_map(u16::to_le_bytes).collect());
            cases.push(units.flat_map(u16::to_be_bytes).collect());
        }
        for c in cases {
            let d = decode(&c, |_| None);
            assert_eq!(d.text, s);
            assert_eq!(d.encode(s, None).0, c);
        }
        let latin = b"<?xml version='1.0' encoding='ISO-8859-1'?><a>caf\xE9</a>";
        let d = decode(latin, |h| named(h, "encoding"));
        assert!(d.text.contains("café"));
        assert_eq!(d.encode(&d.text, None).0, latin);
        let (b, moved) = d.encode("日", Some(numeric_reference));
        assert_eq!((b.as_slice(), moved), (b"&#26085;".as_slice(), false));
        assert!(d.encode("日", None).1);
    }
}
