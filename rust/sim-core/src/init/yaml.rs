//! The YAML the engine's configs are written in, read the way PyYAML 6's `safe_load` reads it.
//!
//! Covered: block mappings (any indentation), block sequences, flow sequences and mappings
//! (nested, across lines), plain, single- and double-quoted scalars, comments, `---`. Plain
//! scalars get PyYAML's YAML 1.1 implicit types, quirks included, because the reference engine
//! sees them: `on`/`off`/`yes`/`no` are booleans (so `on:` is the key `True`), `1e9` and
//! `1.0e9` are strings (a float needs a dot and a signed exponent), `010` is octal 8, `1_000` is
//! 1000, `1:30` is 90, `~`/`null`/empty are None, `-.5` is a string but `.5` and `-0.5` are floats.
//! Anything else YAML allows (anchors, tags, block scalars, multi-line plain scalars, dates,
//! complex keys) is refused with its line, never guessed.

use super::py::Py;
use crate::bail;
use crate::error::Result;

/// `yaml.safe_load(text)`.
pub fn load(text: &str) -> Result<Py> {
    let lines = prepare(text)?;
    if lines.is_empty() {
        return Ok(Py::None);
    }
    let mut p = Parser { lines, at: 0 };
    let first = p.lines[0].indent;
    let v = p.block(first)?;
    if p.at < p.lines.len() {
        bail!("yaml line {}: unexpected indentation", p.lines[p.at].no);
    }
    Ok(v)
}

#[derive(Debug, Clone)]
struct Line {
    no: usize,
    indent: usize,
    text: String, // without indentation, comment or trailing blanks
}

/// Drop blank lines, comments and document markers; refuse tabs in indentation.
fn prepare(text: &str) -> Result<Vec<Line>> {
    let mut out = vec![];
    for (i, raw) in text.lines().enumerate() {
        let no = i + 1;
        let body = raw.trim_start_matches(' ');
        if body.starts_with('\t') {
            bail!("yaml line {no}: tab in indentation");
        }
        let indent = raw.len() - body.len();
        let t = strip_comment(body);
        let t = t.trim_end_matches([' ', '\t']);
        if t.is_empty() {
            continue;
        }
        if indent == 0 && (t == "---" || t == "...") {
            continue;
        }
        if indent == 0 && t.starts_with('%') {
            bail!("yaml line {no}: directives are not supported");
        }
        out.push(Line { no, indent, text: t.to_string() });
    }
    Ok(out)
}

/// The line up to a comment: `#` at the start or after a blank, outside quotes.
fn strip_comment(s: &str) -> &str {
    let b = s.as_bytes();
    let (mut sq, mut dq) = (false, false);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if dq {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                dq = false;
            }
        } else if sq {
            if c == b'\'' {
                sq = false;
            }
        } else if c == b'"' && (i == 0 || starts_scalar(b[i - 1])) {
            dq = true;
        } else if c == b'\'' && (i == 0 || starts_scalar(b[i - 1])) {
            sq = true;
        } else if c == b'#' && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') {
            return &s[..i];
        }
        i += 1;
    }
    s
}

/// A quote only opens a quoted scalar where a scalar can begin.
fn starts_scalar(prev: u8) -> bool {
    matches!(prev, b' ' | b'\t' | b'[' | b'{' | b',' | b':' | b'-')
}

struct Parser {
    lines: Vec<Line>,
    at: usize,
}

impl Parser {
    fn cur(&self) -> Option<&Line> {
        self.lines.get(self.at)
    }

    /// The block node starting at the current line, whose lines are indented exactly `indent`.
    fn block(&mut self, indent: usize) -> Result<Py> {
        let l = self.cur().expect("a line").clone();
        if l.text == "-" || l.text.starts_with("- ") {
            self.sequence(indent)
        } else if find_colon(&l.text).is_some() {
            self.mapping(indent)
        } else {
            // a lone scalar or flow node (a document like "7" or "[1, 2]")
            self.at += 1;
            let text = self.flow_continuation(l.text.clone(), &l)?;
            let v = node(&text, l.no)?;
            if let Some(n) = self.cur() {
                if n.indent > indent {
                    bail!("yaml line {}: multi-line plain scalars are not supported", n.no);
                }
            }
            Ok(v)
        }
    }

    fn mapping(&mut self, indent: usize) -> Result<Py> {
        let mut map = Py::Dict(vec![]);
        while let Some(l) = self.cur().cloned() {
            if l.indent < indent {
                break;
            }
            if l.indent > indent {
                bail!("yaml line {}: unexpected indentation", l.no);
            }
            if l.text == "-" || l.text.starts_with("- ") {
                bail!("yaml line {}: a sequence item where a mapping key was expected", l.no);
            }
            let Some(c) = find_colon(&l.text) else { bail!("yaml line {}: expected `key: value`", l.no) };
            let key = key_node(&l.text[..c], l.no)?;
            let rest = l.text[c + 1..].trim_start_matches([' ', '\t']).to_string();
            self.at += 1;
            let value = self.value_after(rest, &l, indent, true)?;
            map.set(key, value)?;
        }
        Ok(map)
    }

    fn sequence(&mut self, indent: usize) -> Result<Py> {
        let mut items = vec![];
        while let Some(l) = self.cur().cloned() {
            if l.indent < indent {
                break;
            }
            if l.indent > indent {
                bail!("yaml line {}: unexpected indentation", l.no);
            }
            if !(l.text == "-" || l.text.starts_with("- ")) {
                break;
            }
            let rest = l.text[1..].trim_start_matches(' ').to_string();
            self.at += 1;
            if !rest.is_empty() && find_colon(&rest).is_some() && !rest.starts_with(['[', '{', '"', '\'']) {
                // "- key: value" opens a mapping indented at the item's content
                let inner = indent + (l.text.len() - rest.len());
                self.lines.insert(self.at, Line { no: l.no, indent: inner, text: rest });
                items.push(self.mapping(inner)?);
            } else {
                items.push(self.value_after(rest, &l, indent, false)?);
            }
        }
        Ok(Py::List(items))
    }

    /// The value of a `key:` or `-` whose remaining text is `rest`.
    fn value_after(&mut self, rest: String, l: &Line, indent: usize, in_map: bool) -> Result<Py> {
        if rest.is_empty() {
            return match self.cur().cloned() {
                Some(n) if n.indent > indent => self.block(n.indent),
                // YAML lets a mapping's sequence value sit at the key's own indentation
                Some(n) if in_map && n.indent == indent && (n.text == "-" || n.text.starts_with("- ")) => {
                    self.sequence(indent)
                }
                _ => Ok(Py::None),
            };
        }
        let text = self.flow_continuation(rest, l)?;
        let v = node(&text, l.no)?;
        if let Some(n) = self.cur() {
            if n.indent > indent {
                bail!("yaml line {}: multi-line plain scalars are not supported", n.no);
            }
        }
        Ok(v)
    }

    /// A flow collection may continue on the next lines until its brackets close.
    fn flow_continuation(&mut self, mut text: String, l: &Line) -> Result<String> {
        if !text.starts_with(['[', '{']) {
            return Ok(text);
        }
        while depth(&text)? > 0 {
            let Some(n) = self.cur().cloned() else { bail!("yaml line {}: unclosed flow collection", l.no) };
            text.push(' ');
            text.push_str(&n.text);
            self.at += 1;
        }
        Ok(text)
    }
}

/// Bracket depth at the end of `s`, outside quotes.
fn depth(s: &str) -> Result<i32> {
    let b = s.as_bytes();
    let (mut d, mut sq, mut dq, mut i) = (0i32, false, false, 0);
    while i < b.len() {
        let c = b[i];
        if dq {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                dq = false;
            }
        } else if sq {
            if c == b'\'' {
                sq = false;
            }
        } else {
            match c {
                b'"' => dq = true,
                b'\'' => sq = true,
                b'[' | b'{' => d += 1,
                b']' | b'}' => d -= 1,
                _ => {}
            }
        }
        i += 1;
    }
    Ok(d)
}

/// The `:` that ends a block mapping key (followed by a blank or the end), outside quotes
/// and brackets.
fn find_colon(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let (mut sq, mut dq, mut d, mut i) = (false, false, 0i32, 0);
    if b.first().is_some_and(|c| matches!(c, b'[' | b'{')) {
        return None;
    }
    while i < b.len() {
        let c = b[i];
        if dq {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                dq = false;
            }
        } else if sq {
            if c == b'\'' {
                sq = false;
            }
        } else {
            match c {
                b'"' if i == 0 => dq = true,
                b'\'' if i == 0 => sq = true,
                b'[' | b'{' => d += 1,
                b']' | b'}' => d -= 1,
                b':' if d == 0 && (i + 1 == b.len() || b[i + 1] == b' ' || b[i + 1] == b'\t') => return Some(i),
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn key_node(s: &str, no: usize) -> Result<Py> {
    let s = s.trim_end_matches([' ', '\t']);
    if s.starts_with(['[', '{', '?', '&', '*', '!', '|', '>']) {
        bail!("yaml line {no}: key {s:?} is not supported");
    }
    let v = node(s, no)?;
    if matches!(v, Py::List(_) | Py::Dict(_)) {
        bail!("yaml line {no}: unhashable key");
    }
    Ok(v)
}

/// One scalar or flow node, the whole of `s`.
fn node(s: &str, no: usize) -> Result<Py> {
    let mut f = Flow { b: s.as_bytes(), i: 0, no };
    let v = f.value(false)?;
    f.blanks();
    if f.i != f.b.len() {
        bail!("yaml line {no}: unexpected {:?}", &s[f.i..]);
    }
    Ok(v)
}

struct Flow<'a> {
    b: &'a [u8],
    i: usize,
    no: usize,
}

impl Flow<'_> {
    fn blanks(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn value(&mut self, in_flow: bool) -> Result<Py> {
        self.blanks();
        match self.peek() {
            Some(b'[') => self.seq(),
            Some(b'{') => self.map(),
            Some(b'"') => Ok(Py::Str(self.double()?)),
            Some(b'\'') => Ok(Py::Str(self.single()?)),
            Some(b'&' | b'*' | b'!' | b'|' | b'>' | b'%' | b'@' | b'`') => {
                bail!("yaml line {}: {:?} is not supported", self.no, self.peek().map(char::from))
            }
            _ => {
                let s = self.plain(in_flow);
                resolve(&s, self.no)
            }
        }
    }

    fn seq(&mut self) -> Result<Py> {
        self.i += 1;
        let mut items = vec![];
        loop {
            self.blanks();
            match self.peek() {
                Some(b']') => {
                    self.i += 1;
                    return Ok(Py::List(items));
                }
                None => bail!("yaml line {}: unclosed [", self.no),
                _ => {}
            }
            let v = self.value(true)?;
            self.blanks();
            if self.peek() == Some(b':') {
                bail!("yaml line {}: single-pair mappings inside [ ] are not supported", self.no);
            }
            items.push(v);
            self.blanks();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {}
                _ => bail!("yaml line {}: expected , or ] in a flow sequence", self.no),
            }
        }
    }

    fn map(&mut self) -> Result<Py> {
        self.i += 1;
        let mut m = Py::Dict(vec![]);
        loop {
            self.blanks();
            match self.peek() {
                Some(b'}') => {
                    self.i += 1;
                    return Ok(m);
                }
                None => bail!("yaml line {}: unclosed {{", self.no),
                _ => {}
            }
            let k = self.value(true)?;
            if matches!(k, Py::List(_) | Py::Dict(_)) {
                bail!("yaml line {}: unhashable key", self.no);
            }
            self.blanks();
            let v = if self.peek() == Some(b':') {
                self.i += 1;
                self.blanks();
                if matches!(self.peek(), Some(b',' | b'}')) {
                    Py::None
                } else {
                    self.value(true)?
                }
            } else {
                Py::None
            };
            m.set(k, v)?;
            self.blanks();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {}
                _ => bail!("yaml line {}: expected , or }} in a flow mapping", self.no),
            }
        }
    }

    /// A plain scalar: in a flow collection it stops at `,` `[` `]` `{` `}` and `: `; in
    /// block context it runs to the end.
    fn plain(&mut self, in_flow: bool) -> String {
        let start = self.i;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if in_flow && matches!(c, b',' | b'[' | b']' | b'{' | b'}') {
                break;
            }
            if c == b':' {
                let next = self.b.get(self.i + 1).copied();
                if next.is_none()
                    || matches!(next, Some(b' ' | b'\t'))
                    || in_flow && matches!(next, Some(b',' | b']' | b'}'))
                {
                    break;
                }
            }
            self.i += 1;
        }
        String::from_utf8_lossy(&self.b[start..self.i]).trim_end_matches([' ', '\t']).to_string()
    }

    fn single(&mut self) -> Result<String> {
        self.i += 1;
        let mut out = vec![];
        loop {
            match self.peek() {
                None => bail!("yaml line {}: unclosed '", self.no),
                Some(b'\'') if self.b.get(self.i + 1) == Some(&b'\'') => {
                    out.push(b'\'');
                    self.i += 2;
                }
                Some(b'\'') => {
                    self.i += 1;
                    return Ok(String::from_utf8_lossy(&out).into_owned());
                }
                Some(c) => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
    }

    fn double(&mut self) -> Result<String> {
        self.i += 1;
        let mut out = String::new();
        let start = self.i;
        let mut buf: Vec<u8> = vec![];
        let _ = start;
        loop {
            match self.peek() {
                None => bail!("yaml line {}: unclosed \"", self.no),
                Some(b'"') => {
                    self.i += 1;
                    out.push_str(&String::from_utf8_lossy(&buf));
                    return Ok(out);
                }
                Some(b'\\') => {
                    out.push_str(&String::from_utf8_lossy(&buf));
                    buf.clear();
                    let e = self.b.get(self.i + 1).copied();
                    self.i += 2;
                    let simple = match e {
                        Some(b'0') => Some('\0'),
                        Some(b'a') => Some('\u{7}'),
                        Some(b'b') => Some('\u{8}'),
                        Some(b't' | b'\t') => Some('\t'),
                        Some(b'n') => Some('\n'),
                        Some(b'v') => Some('\u{b}'),
                        Some(b'f') => Some('\u{c}'),
                        Some(b'r') => Some('\r'),
                        Some(b'e') => Some('\u{1b}'),
                        Some(b' ') => Some(' '),
                        Some(b'"') => Some('"'),
                        Some(b'/') => Some('/'),
                        Some(b'\\') => Some('\\'),
                        Some(b'N') => Some('\u{85}'),
                        Some(b'_') => Some('\u{a0}'),
                        Some(b'L') => Some('\u{2028}'),
                        Some(b'P') => Some('\u{2029}'),
                        _ => None,
                    };
                    if let Some(c) = simple {
                        out.push(c);
                        continue;
                    }
                    let n = match e {
                        Some(b'x') => 2,
                        Some(b'u') => 4,
                        Some(b'U') => 8,
                        _ => bail!("yaml line {}: unknown escape \\{:?}", self.no, e.map(char::from)),
                    };
                    let hex = std::str::from_utf8(self.b.get(self.i..self.i + n).unwrap_or_default()).unwrap_or("");
                    let Some(c) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) else {
                        bail!("yaml line {}: bad escape", self.no)
                    };
                    out.push(c);
                    self.i += n;
                }
                Some(c) => {
                    buf.push(c);
                    self.i += 1;
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------
// PyYAML's implicit resolvers (resolver.py) and safe constructors (constructor.py)
// ------------------------------------------------------------------------------------------

fn digits_us(s: &[u8], i: &mut usize, allowed: fn(u8) -> bool) -> usize {
    let st = *i;
    while *i < s.len() && (allowed(s[*i]) || s[*i] == b'_') {
        *i += 1;
    }
    *i - st
}

fn sign(s: &[u8], i: &mut usize) {
    if *i < s.len() && matches!(s[*i], b'-' | b'+') {
        *i += 1;
    }
}

fn dec(c: u8) -> bool {
    c.is_ascii_digit()
}

/// `(?::[0-5]?[0-9])+` at `i`; true when at least one group matched.
fn sexa_groups(s: &[u8], i: &mut usize) -> bool {
    let mut n = 0;
    loop {
        let st = *i;
        if *i < s.len() && s[*i] == b':' {
            let mut j = *i + 1;
            // [0-5]?[0-9]: try two digits (first 0-5), else one
            if j + 1 < s.len() && (b'0'..=b'5').contains(&s[j]) && dec(s[j + 1]) {
                j += 2;
            } else if j < s.len() && dec(s[j]) {
                j += 1;
            } else {
                *i = st;
                break;
            }
            *i = j;
            n += 1;
        } else {
            break;
        }
    }
    n > 0
}

/// A full match of `[eE][-+][0-9]+` from `i` to the end, or nothing left.
fn exp_to_end(s: &[u8], i: usize) -> bool {
    if i == s.len() {
        return true;
    }
    if !matches!(s[i], b'e' | b'E') || i + 2 > s.len() || !matches!(s.get(i + 1), Some(b'-' | b'+')) {
        return false;
    }
    let rest = &s[i + 2..];
    !rest.is_empty() && rest.iter().all(|c| c.is_ascii_digit())
}

fn is_float(s: &str) -> bool {
    let b = s.as_bytes();
    // [-+]?(?:[0-9][0-9_]*)\.[0-9_]*(?:[eE][-+][0-9]+)?
    {
        let mut i = 0;
        sign(b, &mut i);
        if i < b.len() && dec(b[i]) {
            i += 1;
            digits_us(b, &mut i, dec);
            if i < b.len() && b[i] == b'.' {
                i += 1;
                digits_us(b, &mut i, dec);
                if exp_to_end(b, i) {
                    return true;
                }
            }
        }
    }
    // \.[0-9][0-9_]*(?:[eE][-+][0-9]+)?
    if b.len() >= 2 && b[0] == b'.' && dec(b[1]) {
        let mut i = 2;
        digits_us(b, &mut i, dec);
        if exp_to_end(b, i) {
            return true;
        }
    }
    // [-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*
    {
        let mut i = 0;
        sign(b, &mut i);
        if i < b.len() && dec(b[i]) {
            i += 1;
            digits_us(b, &mut i, dec);
            if sexa_groups(b, &mut i) && i < b.len() && b[i] == b'.' {
                i += 1;
                digits_us(b, &mut i, dec);
                if i == b.len() {
                    return true;
                }
            }
        }
    }
    // [-+]?\.(?:inf|Inf|INF) | \.(?:nan|NaN|NAN)
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    matches!(t, ".inf" | ".Inf" | ".INF") || matches!(s, ".nan" | ".NaN" | ".NAN")
}

fn is_int(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    sign(b, &mut i);
    let r = &b[i..];
    let all = |r: &[u8], f: fn(u8) -> bool| r.iter().all(|&c| f(c) || c == b'_');
    // 0b[0-1_]+
    if r.len() > 2 && r.starts_with(b"0b") && all(&r[2..], |c| c == b'0' || c == b'1') {
        return true;
    }
    // 0[0-7_]+
    if r.len() > 1 && r[0] == b'0' && all(&r[1..], |c| (b'0'..=b'7').contains(&c)) {
        return true;
    }
    // 0|[1-9][0-9_]*
    if r == b"0" || (!r.is_empty() && (b'1'..=b'9').contains(&r[0]) && all(&r[1..], dec)) {
        return true;
    }
    // 0x[0-9a-fA-F_]+
    if r.len() > 2 && r.starts_with(b"0x") && all(&r[2..], |c| c.is_ascii_hexdigit()) {
        return true;
    }
    // [1-9][0-9_]*(?::[0-5]?[0-9])+
    if !r.is_empty() && (b'1'..=b'9').contains(&r[0]) {
        let mut j = 1;
        digits_us(r, &mut j, dec);
        if sexa_groups(r, &mut j) && j == r.len() {
            return true;
        }
    }
    false
}

fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 8 && b[..4].iter().all(|c| c.is_ascii_digit()) && b[4] == b'-'
}

/// The type PyYAML gives a plain scalar, and its value.
pub fn resolve(s: &str, no: usize) -> Result<Py> {
    let first = s.as_bytes().first().copied();
    // resolvers are tried in the order PyYAML adds them, among those registered for the first char
    if matches!(first, Some(b'y' | b'Y' | b'n' | b'N' | b't' | b'T' | b'f' | b'F' | b'o' | b'O'))
        && matches!(
            s,
            "yes"
                | "Yes"
                | "YES"
                | "no"
                | "No"
                | "NO"
                | "true"
                | "True"
                | "TRUE"
                | "false"
                | "False"
                | "FALSE"
                | "on"
                | "On"
                | "ON"
                | "off"
                | "Off"
                | "OFF"
        )
    {
        return Ok(Py::Bool(matches!(s.to_ascii_lowercase().as_str(), "yes" | "true" | "on")));
    }
    let numeric_first = matches!(first, Some(b'-' | b'+' | b'0'..=b'9'));
    if (numeric_first || first == Some(b'.')) && is_float(s) {
        return float(s, no);
    }
    if numeric_first && is_int(s) {
        return int(s, no);
    }
    if first == Some(b'<') && s == "<<" {
        bail!("yaml line {no}: merge keys are not supported");
    }
    if s.is_empty() || matches!(s, "~" | "null" | "Null" | "NULL") {
        return Ok(Py::None);
    }
    if first.is_some_and(|c| c.is_ascii_digit()) && is_timestamp(s) && s.len() >= 10 {
        let b = s.as_bytes();
        if b[4] == b'-' {
            bail!("yaml line {no}: {s:?} reads as a date in PyYAML; dates are not supported");
        }
    }
    if s == "=" {
        bail!("yaml line {no}: '=' has no safe constructor in PyYAML");
    }
    Ok(Py::Str(s.to_string()))
}

fn int(s: &str, no: usize) -> Result<Py> {
    let v: String = s.chars().filter(|&c| c != '_').collect();
    let neg = v.starts_with('-');
    let v = v.trim_start_matches(['-', '+']);
    let mag: i128 = if v == "0" {
        return Ok(Py::Int(0));
    } else if let Some(b) = v.strip_prefix("0b") {
        i128::from_str_radix(b, 2).map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}")))?
    } else if let Some(h) = v.strip_prefix("0x") {
        i128::from_str_radix(h, 16).map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}")))?
    } else if v.starts_with('0') {
        i128::from_str_radix(v, 8).map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}")))?
    } else if v.contains(':') {
        let mut acc: i128 = 0;
        for part in v.split(':') {
            acc =
                acc * 60 + part.parse::<i128>().map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}")))?;
        }
        acc
    } else {
        v.parse::<i128>().map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}")))?
    };
    let x = if neg { -mag } else { mag };
    match i64::try_from(x) {
        Ok(x) => Ok(Py::Int(x)),
        Err(_) => bail!("yaml line {no}: {s} does not fit in 64 bits"),
    }
}

fn float(s: &str, no: usize) -> Result<Py> {
    let v: String = s.chars().filter(|&c| c != '_').collect::<String>().to_ascii_lowercase();
    let neg = v.starts_with('-');
    let v = v.strip_prefix(['-', '+']).unwrap_or(&v).to_string();
    let sgn = if neg { -1.0 } else { 1.0 };
    if v == ".inf" {
        return Ok(Py::Float(sgn * f64::INFINITY));
    }
    if v == ".nan" {
        // PyYAML's `-inf / inf`: its sign bit is the FPU's default NaN, which no config output
        // (repr, JSON) shows and no comparison can see
        return Ok(Py::Float(f64::NAN));
    }
    if v.contains(':') {
        // digits reversed, value += digit * base, base *= 60 (floats throughout, as PyYAML)
        let parts: Vec<f64> = v
            .split(':')
            .map(|p| p.parse::<f64>().map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}"))))
            .collect::<Result<_>>()?;
        let (mut val, mut base) = (0.0f64, 1.0f64);
        for d in parts.iter().rev() {
            val += d * base;
            base *= 60.0;
        }
        return Ok(Py::Float(sgn * val));
    }
    // Python's float() reads "1." and ".5"; Rust's parse does too (both correctly rounded)
    let x: f64 = v.parse().map_err(|e| crate::Error::new(format!("yaml line {no}: {s}: {e}")))?;
    Ok(Py::Float(sgn * x))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::py::to_json;

    fn j(s: &str) -> String {
        to_json(&load(s).unwrap())
    }

    #[test]
    fn yaml_1_1_scalars_as_pyyaml_reads_them() {
        assert_eq!(j("a: on\nb: off\nc: yes\nd: No\ne: TRUE"), r#"{"a":true,"b":false,"c":true,"d":false,"e":true}"#);
        assert_eq!(j("on: 1"), r#"{"$pairs":[[true,1]]}"#);
        assert_eq!(
            j("a: 1e9\nb: 1.0e9\nc: 1.0e+9\nd: .5\ne: -.5\nf: -0.5"),
            r#"{"a":"1e9","b":"1.0e9","c":1000000000.0,"d":0.5,"e":"-.5","f":-0.5}"#
        );
        assert_eq!(
            j("a: 010\nb: 0x1f\nc: 1_000\nd: 1:30\ne: 0b11\nf: 08\ng: -0"),
            r#"{"a":8,"b":31,"c":1000,"d":90,"e":3,"f":"08","g":0}"#
        );
        assert_eq!(
            j("a: ~\nb: null\nc:\nd: 'x # y'\ne: \"q\\tq\""),
            r#"{"a":null,"b":null,"c":null,"d":"x # y","e":"q\tq"}"#
        );
        assert_eq!(
            j("a: [1, 2.5, x y, [3]]\nb: {k: v, n: 1,\n   m: [on]}"),
            r#"{"a":[1,2.5,"x y",[3]],"b":{"k":"v","n":1,"m":[true]}}"#
        );
        assert_eq!(j("a: .inf\nb: -.Inf"), r#"{"a":{"$float":"inf"},"b":{"$float":"-inf"}}"#);
    }

    #[test]
    fn unsupported_yaml_is_refused() {
        for bad in ["a: &x 1", "a: *x", "a: !!str 1", "a: |\n  t", "a: 2026-12-17", "a: b\n  c"] {
            assert!(load(bad).is_err(), "{bad:?} should be refused");
        }
    }
}
