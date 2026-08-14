use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenKind {
    Whitespace,
    Comment,
    Ident,
    String,
    Number,
    Punct,
    Error,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub kind: TokenKind,
    pub range: Range<usize>,
}
#[derive(Debug, Clone)]
pub struct LosslessCst {
    source: String,
    tokens: Vec<Token>,
    diagnostics: Vec<SyntaxDiagnostic>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyntaxDiagnostic {
    pub code: &'static str,
    pub range: Range<usize>,
    pub message: String,
}
impl LosslessCst {
    pub fn parse(source: String) -> Self {
        let (tokens, mut diagnostics) = lex(&source);
        validate_balanced(&source, &tokens, &mut diagnostics);
        validate_header(&source, &tokens, &mut diagnostics);
        Self {
            source,
            tokens,
            diagnostics,
        }
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }
    pub fn diagnostics(&self) -> &[SyntaxDiagnostic] {
        &self.diagnostics
    }
    pub fn roundtrip(&self) -> String {
        self.source.clone()
    }
    pub fn replace_range(&self, range: Range<usize>, replacement: &str) -> AuraliaResult<String> {
        if range.start > range.end
            || range.end > self.source.len()
            || !self.source.is_char_boundary(range.start)
            || !self.source.is_char_boundary(range.end)
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid source edit range".into(),
            ));
        }
        let mut out = String::with_capacity(self.source.len() - range.len() + replacement.len());
        out.push_str(&self.source[..range.start]);
        out.push_str(replacement);
        out.push_str(&self.source[range.end..]);
        Ok(out)
    }
}
fn lex(s: &str) -> (Vec<Token>, Vec<SyntaxDiagnostic>) {
    let b = s.as_bytes();
    let mut i = 0;
    let mut t = Vec::new();
    let mut d = Vec::new();
    while i < b.len() {
        let start = i;
        let kind = match b[i] {
            c if c.is_ascii_whitespace() => {
                i += 1;
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1
                }
                TokenKind::Whitespace
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < b.len() && b[i] != b'\n' {
                    i += 1
                }
                TokenKind::Comment
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1
                }
                if i + 1 < b.len() {
                    i += 2
                } else {
                    d.push(SyntaxDiagnostic {
                        code: "AUR0001",
                        range: start..b.len(),
                        message: "unterminated block comment".into(),
                    });
                    i = b.len()
                }
                TokenKind::Comment
            }
            b'"' => {
                i += 1;
                let mut closed = false;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i = (i + 2).min(b.len())
                    } else if b[i] == b'"' {
                        i += 1;
                        closed = true;
                        break;
                    } else {
                        i += 1
                    }
                }
                if !closed {
                    d.push(SyntaxDiagnostic {
                        code: "AUR0002",
                        range: start..i,
                        message: "unterminated string".into(),
                    })
                }
                TokenKind::String
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                i += 1;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1
                }
                TokenKind::Ident
            }
            c if c.is_ascii_digit()
                || c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit) =>
            {
                i += 1;
                while i < b.len()
                    && (b[i].is_ascii_digit()
                        || matches!(b[i], b'.' | b'_' | b'e' | b'E' | b'+' | b'-'))
                {
                    i += 1
                }
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1
                }
                TokenKind::Number
            }
            _ => {
                let ch = s[i..].chars().next().expect("character");
                i += ch.len_utf8();
                TokenKind::Punct
            }
        };
        t.push(Token {
            kind,
            range: start..i,
        })
    }
    (t, d)
}
fn significant<'a>(s: &'a str, t: &'a [Token]) -> impl Iterator<Item = (&'a str, &'a Token)> {
    t.iter()
        .filter(|v| !matches!(v.kind, TokenKind::Whitespace | TokenKind::Comment))
        .map(|v| (&s[v.range.clone()], v))
}
fn validate_header(s: &str, t: &[Token], d: &mut Vec<SyntaxDiagnostic>) {
    let mut it = significant(s, t);
    let valid = matches!(
        (it.next(), it.next(), it.next()),
        (Some(("auralia", _)), Some(("\"0.4\"", _)), Some((";", _)))
    );
    if !valid {
        d.push(SyntaxDiagnostic {
            code: "AUR0003",
            range: 0..0,
            message: "file must begin with `auralia \"0.4\";`".into(),
        })
    }
}
fn validate_balanced(s: &str, t: &[Token], d: &mut Vec<SyntaxDiagnostic>) {
    let mut stack: Vec<(&str, usize)> = Vec::new();
    for (v, tok) in significant(s, t) {
        match v {
            "{" | "(" | "[" => stack.push((v, tok.range.start)),
            "}" | ")" | "]" => {
                let expected = match v {
                    "}" => "{",
                    ")" => "(",
                    _ => "[",
                };
                if stack.pop().is_none_or(|(open, _)| open != expected) {
                    d.push(SyntaxDiagnostic {
                        code: "AUR0004",
                        range: tok.range.clone(),
                        message: "unmatched delimiter".into(),
                    })
                }
            }
            _ => {}
        }
    }
    for (_, at) in stack {
        d.push(SyntaxDiagnostic {
            code: "AUR0005",
            range: at..at + 1,
            message: "unclosed delimiter".into(),
        })
    }
}
