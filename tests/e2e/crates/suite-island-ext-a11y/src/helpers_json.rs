//! Pure-`std` JSON parser and typed value inspector for E2E fixtures and IPC payloads.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use deskr_e2e_harness::HarnessError;

const MAX_JSON_DEPTH: usize = 128;

/// Parsed JSON value tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum JsonVal {
    /// JSON `null`.
    Null,
    /// JSON boolean.
    Bool(bool),
    /// JSON number stored as `f64`.
    Num(f64),
    /// JSON string.
    Str(String),
    /// JSON array.
    Arr(Vec<JsonVal>),
    /// JSON object with sorted keys.
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    /// Parses a complete JSON document from `input`.
    pub(crate) fn parse(input: &str) -> Result<Self, HarnessError> {
        let trimmed = input.trim_start_matches('\u{FEFF}');
        let mut parser = Parser {
            src: trimmed.as_bytes(),
            pos: 0,
        };
        let val = parser.parse_value(0)?;
        parser.skip_ws();
        if parser.pos != parser.src.len() {
            return Err(HarnessError::Probe(format!(
                "trailing characters at byte {} in JSON",
                parser.pos
            )));
        }
        Ok(val)
    }

    /// Looks up `key` when `self` is an object.
    pub(crate) fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Obj(map) => map.get(key),
            _ => None,
        }
    }

    /// Returns the string slice when `self` is [`JsonVal::Str`].
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the numeric value when `self` is [`JsonVal::Num`].
    pub(crate) const fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// Returns an exact non-negative `u64` when `self` is an unsigned integer JSON number.
    pub(crate) fn as_u64(&self) -> Option<u64> {
        let n = self.as_f64()?;
        if !n.is_finite() || n.fract() != 0.0 || n < 0.0 || n > (u64::MAX as f64) {
            return None;
        }
        Some(n as u64)
    }

    /// Returns the slice when `self` is [`JsonVal::Arr`].
    pub(crate) fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Arr(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Returns a required string field or descriptive [`HarnessError`].
    pub(crate) fn req_str(&self, field: &str) -> Result<&str, HarnessError> {
        self.get(field)
            .and_then(Self::as_str)
            .ok_or_else(|| HarnessError::Probe(format!("JSON missing string '{field}'")))
    }

    /// Returns a required `f64` field or descriptive [`HarnessError`].
    pub(crate) fn req_f64(&self, field: &str) -> Result<f64, HarnessError> {
        self.get(field)
            .and_then(Self::as_f64)
            .ok_or_else(|| HarnessError::Probe(format!("JSON missing number '{field}'")))
    }

    /// Returns a required array field or descriptive [`HarnessError`].
    pub(crate) fn req_arr(&self, field: &str) -> Result<&[Self], HarnessError> {
        self.get(field)
            .and_then(Self::as_array)
            .ok_or_else(|| HarnessError::Probe(format!("JSON missing array '{field}'")))
    }
}

/// Encodes `s` as a valid double-quoted JSON string literal.
#[allow(dead_code)]
pub(crate) fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r"\\"),
            '\x08' => out.push_str(r"\b"),
            '\x0C' => out.push_str(r"\f"),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            '\t' => out.push_str(r"\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while let Some(&b) = self.src.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn err(&self, msg: &str) -> HarnessError {
        HarnessError::Probe(format!("JSON parse error at byte {}: {msg}", self.pos))
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, HarnessError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.err("JSON nesting depth limit exceeded"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'n') => self.expect_bytes(b"null").map(|()| JsonVal::Null),
            Some(b't') => self.expect_bytes(b"true").map(|()| JsonVal::Bool(true)),
            Some(b'f') => self.expect_bytes(b"false").map(|()| JsonVal::Bool(false)),
            Some(b'"') => self.parse_string().map(JsonVal::Str),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            _ => Err(self.err("unexpected token")),
        }
    }

    fn expect_bytes(&mut self, literal: &[u8]) -> Result<(), HarnessError> {
        if self.src.get(self.pos..self.pos + literal.len()) == Some(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(self.err("invalid literal"))
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, HarnessError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(self.err("expected ',' or ']' in array")),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, HarnessError> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("expected string object key"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.err("expected ':' after object key"));
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                _ => return Err(self.err("expected ',' or '}' in object")),
            }
        }
    }

    fn parse_number(&mut self) -> Result<JsonVal, HarnessError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.err("leading zero in number"));
                }
            }
            Some(b'1'..=b'9') => self.consume_digits()?,
            _ => return Err(self.err("expected digit")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            self.consume_digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            self.consume_digits()?;
        }
        let slice = std::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| self.err("invalid UTF-8 in number"))?;
        let val = slice
            .parse::<f64>()
            .map_err(|e| self.err(&format!("invalid number '{slice}': {e}")))?;
        if !val.is_finite() {
            return Err(self.err(&format!("non-finite number '{slice}'")));
        }
        Ok(JsonVal::Num(val))
    }

    fn consume_digits(&mut self) -> Result<(), HarnessError> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.err("expected digit"));
        }
        Ok(())
    }

    fn parse_string(&mut self) -> Result<String, HarnessError> {
        self.pos += 1;
        let mut out = String::new();
        while let Some(b) = self.peek() {
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                self.parse_escape(&mut out)?;
                continue;
            }
            if b < 0x20 {
                return Err(self.err("unescaped control character in string"));
            }
            let rest = std::str::from_utf8(&self.src[self.pos..])
                .map_err(|_| self.err("invalid UTF-8 in string"))?;
            let ch = rest
                .chars()
                .next()
                .ok_or_else(|| self.err("unexpected EOF"))?;
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err(self.err("unterminated string"))
    }

    fn parse_escape(&mut self, out: &mut String) -> Result<(), HarnessError> {
        let esc = self.peek().ok_or_else(|| self.err("unterminated escape"))?;
        self.pos += 1;
        match esc {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\x08'),
            b'f' => out.push('\x0C'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let code = self.parse_hex4()?;
                if (0xD800..=0xDBFF).contains(&code) {
                    self.expect_bytes(b"\\u")?;
                    let low = self.parse_hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        return Err(self.err("invalid UTF-16 low surrogate"));
                    }
                    let combined =
                        0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                    let ch = char::from_u32(combined)
                        .ok_or_else(|| self.err("invalid UTF-16 surrogate pair"))?;
                    out.push(ch);
                } else {
                    let ch = char::from_u32(u32::from(code))
                        .ok_or_else(|| self.err("invalid unicode scalar"))?;
                    out.push(ch);
                }
            }
            _ => return Err(self.err("unsupported string escape")),
        }
        Ok(())
    }

    fn parse_hex4(&mut self) -> Result<u16, HarnessError> {
        let slice = self
            .src
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| self.err("truncated \\uXXXX escape"))?;
        let text = std::str::from_utf8(slice).map_err(|_| self.err("invalid hex escape"))?;
        let val =
            u16::from_str_radix(text, 16).map_err(|_| self.err("invalid hex digit in \\uXXXX"))?;
        self.pos += 4;
        Ok(val)
    }
}
