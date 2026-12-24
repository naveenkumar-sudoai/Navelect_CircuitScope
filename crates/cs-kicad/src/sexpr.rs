//! A source-location-aware S-expression reader for KiCad files.
//!
//! This is a general S-expression reader, not a handful of regular expressions.
//! Unknown constructs remain in the tree and can be ignored or reported by the
//! importer without breaking unrelated parts of a board.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atom {
    pub text: String,
    pub quoted: bool,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SExpr {
    Atom(Atom),
    List(SList),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SList {
    pub items: Vec<SExpr>,
    pub line: usize,
    pub column: usize,
}

impl SExpr {
    pub fn as_atom(&self) -> Option<&Atom> {
        match self {
            Self::Atom(atom) => Some(atom),
            Self::List(_) => None,
        }
    }

    pub fn as_list(&self) -> Option<&SList> {
        match self {
            Self::List(list) => Some(list),
            Self::Atom(_) => None,
        }
    }
}

impl SList {
    /// The node tag is its first element when that element is a bare or quoted
    /// atom. Numeric tags such as layer ordinals are valid tags too.
    pub fn head(&self) -> Option<&str> {
        self.items.first()?.as_atom().map(|atom| atom.text.as_str())
    }

    pub fn args(&self) -> &[SExpr] {
        self.items.get(1..).unwrap_or(&[])
    }

    pub fn arg(&self, index: usize) -> Option<&SExpr> {
        self.args().get(index)
    }

    pub fn arg_atom(&self, index: usize) -> Option<&Atom> {
        self.arg(index)?.as_atom()
    }

    pub fn arg_str(&self, index: usize) -> Option<&str> {
        self.arg_atom(index).map(|atom| atom.text.as_str())
    }

    pub fn arg_f64(&self, index: usize) -> Option<f64> {
        self.arg_str(index)?.parse().ok()
    }

    pub fn arg_i64(&self, index: usize) -> Option<i64> {
        self.arg_str(index)?.parse().ok()
    }

    pub fn child(&self, tag: &str) -> Option<&SList> {
        self.children().find(|child| child.head() == Some(tag))
    }

    pub fn children(&self) -> impl Iterator<Item = &SList> {
        self.items.iter().filter_map(SExpr::as_list)
    }

    pub fn children_with_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a SList> + 'a {
        self.items
            .iter()
            .filter_map(SExpr::as_list)
            .filter(move |child| child.head() == Some(tag))
    }

    pub fn has_atom(&self, value: &str) -> bool {
        self.args()
            .iter()
            .any(|argument| argument.as_atom().is_some_and(|atom| atom.text == value))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl ParseError {
    fn new(message: impl Into<String>, line: usize, column: usize) -> Self {
        Self {
            message: message.into(),
            line,
            column,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} at line {}, column {}",
            self.message, self.line, self.column
        )
    }
}

impl std::error::Error for ParseError {}

pub fn parse(source: &str) -> Result<SList, ParseError> {
    let mut parser = Parser::new(source);
    parser.skip_whitespace_and_comments();
    if parser.peek().is_none() {
        return Err(parser.error("expected a top-level S-expression"));
    }
    if parser.peek() != Some('(') {
        return Err(parser.error("expected '(' at the start of the document"));
    }
    let root = parser.parse_list(0)?;
    parser.skip_whitespace_and_comments();
    if parser.peek().is_some() {
        return Err(parser.error("unexpected data after the top-level expression"));
    }
    Ok(root)
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
    line: usize,
    column: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            position: 0,
            line: 1,
            column: 1,
        }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.position..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.position += character.len_utf8();
        if character == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(character)
    }

    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError::new(message, self.line, self.column)
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.bump();
            }
            if self.peek() == Some(';') {
                while let Some(character) = self.bump() {
                    if character == '\n' {
                        break;
                    }
                }
                continue;
            }
            break;
        }
    }

    fn parse_list(&mut self, depth: usize) -> Result<SList, ParseError> {
        const MAX_DEPTH: usize = 256;
        if depth > MAX_DEPTH {
            return Err(self.error("S-expression nesting is too deep"));
        }
        let line = self.line;
        let column = self.column;
        debug_assert_eq!(self.peek(), Some('('));
        self.bump();
        let mut items = Vec::new();
        loop {
            self.skip_whitespace_and_comments();
            match self.peek() {
                None => return Err(self.error("unterminated list: expected ')'")),
                Some(')') => {
                    self.bump();
                    return Ok(SList {
                        items,
                        line,
                        column,
                    });
                }
                Some('(') => items.push(SExpr::List(self.parse_list(depth + 1)?)),
                Some('"') => items.push(SExpr::Atom(self.parse_quoted()?)),
                Some(_) => items.push(SExpr::Atom(self.parse_bare()?)),
            }
        }
    }

    fn parse_bare(&mut self) -> Result<Atom, ParseError> {
        let line = self.line;
        let column = self.column;
        let start = self.position;
        while let Some(character) = self.peek() {
            if character.is_whitespace() || matches!(character, '(' | ')' | '"' | ';') {
                break;
            }
            self.bump();
        }
        if self.position == start {
            return Err(self.error("expected an atom"));
        }
        Ok(Atom {
            text: self.source[start..self.position].to_owned(),
            quoted: false,
            line,
            column,
        })
    }

    fn parse_quoted(&mut self) -> Result<Atom, ParseError> {
        let line = self.line;
        let column = self.column;
        debug_assert_eq!(self.peek(), Some('"'));
        self.bump();
        let mut text = String::new();
        loop {
            match self.bump() {
                None => return Err(self.error("unterminated quoted string")),
                Some('"') => {
                    return Ok(Atom {
                        text,
                        quoted: true,
                        line,
                        column,
                    });
                }
                Some('\\') => {
                    let Some(escaped) = self.bump() else {
                        return Err(self.error("unterminated escape sequence"));
                    };
                    match escaped {
                        'n' => text.push('\n'),
                        'r' => text.push('\r'),
                        't' => text.push('\t'),
                        '"' => text.push('"'),
                        '\\' => text.push('\\'),
                        '/' => text.push('/'),
                        'u' => {
                            let mut digits = String::new();
                            for _ in 0..4 {
                                let Some(digit) = self.bump() else {
                                    return Err(self.error("incomplete unicode escape"));
                                };
                                digits.push(digit);
                            }
                            let code = u32::from_str_radix(&digits, 16)
                                .map_err(|_| self.error("invalid unicode escape"))?;
                            let symbol = char::from_u32(code)
                                .ok_or_else(|| self.error("invalid unicode code point"))?;
                            text.push(symbol);
                        }
                        other => {
                            // KiCad has historically emitted both escaped and
                            // literal backslashes in file paths. Preserve an
                            // unrecognised escape rather than losing bytes.
                            text.push('\\');
                            text.push(other);
                        }
                    }
                }
                Some(character) => text.push(character),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_kicad_like_tree() {
        let source = r#"
            (kicad_pcb (version 20260206)
              (footprint "Resistor_SMD:R_0603"
                (at 1.5 -2.25 90)
                (property "Reference" "R1")
                (pad "1" smd rect (at 0 0) (net "GND"))))
        "#;
        let root = parse(source).unwrap();
        assert_eq!(root.head(), Some("kicad_pcb"));
        assert_eq!(root.child("version").unwrap().arg_str(0), Some("20260206"));
        let footprint = root.child("footprint").unwrap();
        assert_eq!(footprint.arg_str(0), Some("Resistor_SMD:R_0603"));
        assert_eq!(footprint.child("at").unwrap().arg_f64(2), Some(90.0));
        assert_eq!(footprint.child("property").unwrap().arg_str(1), Some("R1"));
        assert_eq!(footprint.child("pad").unwrap().arg_str(2), Some("rect"));
    }

    #[test]
    fn decodes_escaped_strings_and_unicode() {
        let root = parse(r#"(x "a\"b\\c\n\u03a9")"#).unwrap();
        assert_eq!(root.children().count(), 0);
        assert_eq!(root.arg_str(0), Some("a\"b\\c\nΩ"));
    }

    #[test]
    fn reports_line_and_column_for_unterminated_lists() {
        let error = parse("(kicad_pcb\n  (version 1)\n").unwrap_err();
        assert!(error.message.contains("unterminated"));
        assert_eq!(error.line, 3);
    }

    #[test]
    fn comments_are_ignored() {
        let root = parse("; top\n(kicad_pcb ; inline\n (version 1))").unwrap();
        assert_eq!(root.head(), Some("kicad_pcb"));
        assert_eq!(root.child("version").unwrap().arg_str(0), Some("1"));
    }
}
