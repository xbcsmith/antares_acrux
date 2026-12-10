// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Minimal Rhai syntax highlighting.

use egui::text::LayoutJob;
use egui::{Color32, FontId, TextFormat};

/// Kind of a highlighted span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    /// Anything else.
    Plain,
    /// A reserved word.
    Keyword,
    /// A numeric literal.
    Number,
    /// A string or character literal.
    Text,
    /// A line or block comment.
    Comment,
}

const KEYWORDS: [&str; 18] = [
    "fn", "let", "const", "if", "else", "while", "loop", "for", "in", "return", "break",
    "continue", "switch", "true", "false", "throw", "try", "catch",
];

/// Splits `source` into spans covering all of it.
#[must_use]
pub fn tokens(source: &str) -> Vec<(Token, &str)> {
    let mut spans: Vec<(Token, &str)> = Vec::new();
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let (token, len) = if rest.starts_with("//") {
            (Token::Comment, rest.find('\n').unwrap_or(rest.len()))
        } else if let Some(body) = rest.strip_prefix("/*") {
            let end = body.find("*/").map_or(rest.len(), |i| i + 4);
            (Token::Comment, end)
        } else if first == '"' || first == '\'' || first == '`' {
            (Token::Text, string_length(rest, first))
        } else if first.is_ascii_digit() {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'));
            (Token::Number, end.unwrap_or(rest.len()))
        } else if first.is_alphabetic() || first == '_' {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'));
            let end = end.unwrap_or(rest.len());
            let token = if KEYWORDS.contains(&&rest[..end]) {
                Token::Keyword
            } else {
                Token::Plain
            };
            (token, end)
        } else {
            (Token::Plain, first.len_utf8())
        };
        let (span, tail) = rest.split_at(len);
        spans.push((token, span));
        rest = tail;
    }
    spans
}

/// Byte length of the quoted literal at the start of `text`.
fn string_length(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (index, c) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote || (c == '\n' && quote != '`') {
            return index + c.len_utf8();
        }
    }
    text.len()
}

/// A colored layout of `source` for a code editor.
#[must_use]
pub fn layout(source: &str, dark: bool) -> LayoutJob {
    let color = |token| match (token, dark) {
        (Token::Plain, true) => Color32::from_gray(220),
        (Token::Plain, false) => Color32::from_gray(20),
        (Token::Keyword, true) => Color32::from_rgb(198, 120, 221),
        (Token::Keyword, false) => Color32::from_rgb(130, 40, 150),
        (Token::Number, true) => Color32::from_rgb(209, 154, 102),
        (Token::Number, false) => Color32::from_rgb(150, 80, 0),
        (Token::Text, true) => Color32::from_rgb(152, 195, 121),
        (Token::Text, false) => Color32::from_rgb(40, 110, 30),
        (Token::Comment, _) => Color32::from_gray(128),
    };
    let mut job = LayoutJob::default();
    for (token, span) in tokens(source) {
        job.append(
            span,
            0.0,
            TextFormat::simple(FontId::monospace(13.0), color(token)),
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokens_cover_the_source_and_classify_spans() {
        let source = "fn f(x) { // hi\n  let s = \"a\\\"b\" + 12; /* c */ }";
        let spans = tokens(source);
        assert_eq!(spans.iter().map(|(_, s)| *s).collect::<String>(), source);
        for expected in [
            (Token::Keyword, "fn"),
            (Token::Comment, "// hi"),
            (Token::Text, "\"a\\\"b\""),
            (Token::Number, "12"),
            (Token::Comment, "/* c */"),
        ] {
            assert!(spans.contains(&expected), "{expected:?}");
        }
        assert_eq!(tokens("\"open").len(), 1, "unterminated string");
    }
}
