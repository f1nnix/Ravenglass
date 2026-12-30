//! What can be said without a parser: the word before a name.

use std::ops::Range;

use memchr::memmem;

use crate::define::places;
use crate::{Kind, Lang};

/// `struct Order`: the word before the name says that it is defined here.
pub(crate) fn kind_before(text: &str, at: usize) -> Option<Kind> {
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let word = |s: &str| s.rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_ascii_lowercase();
    let before = text[line..at].trim_end();
    if before.len() == at - line {
        return None;
    }
    Some(match word(before).as_str() {
        "fn" | "func" | "fun" | "def" | "defp" | "defn" | "function" | "sub" | "proc" | "procedure" | "rpc" | "method" | "query" | "mutation" | "mixin" => Kind::Function,
        "class" | "struct" | "enum" | "union" | "trait" | "interface" | "protocol" | "type" | "record" | "actor" | "message" | "service" | "table" | "view" | "object" | "typedef" | "scalar" | "input" | "contract"
        | "extension" | "data" | "newtype" | "schema" | "resource" => Kind::Type,
        "module" | "mod" | "namespace" | "package" | "defmodule" => Kind::Module,
        "const" | "let" | "var" | "val" | "local" | "static" | "final" | "variable" | "define" => Kind::Value,
        "macro" | "defmacro" => Kind::Macro,
        "case" => Kind::Case,
        _ => return None,
    })
}

/// Whether it is worth parsing a file to find where `name` is defined for
/// others: most only use it, and how it is written tells that at once.
pub fn may_define(lang: Lang, text: &[u8], name: &str) -> bool {
    places(text, name).any(|at| may_be_defined(lang, text, &at))
}

/// By what stands around the name. It may say yes for nothing, but not no.
pub(crate) fn may_be_defined(lang: Lang, text: &[u8], at: &Range<usize>) -> bool {
    let is_letter = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    let line = memchr::memrchr(b'\n', &text[..at.start]).map_or(0, |i| i + 1);
    let before = text[line..at.start].trim_ascii_end();
    let after = text[at.end..text.len().min(at.end + 200)].trim_ascii_start();
    // The name is the first thing in its line.
    let is_first = before.is_empty();
    let prev = before.last().copied().unwrap_or(b'\n');
    let word = &before[before.iter().rposition(|b| !is_letter(*b)).map_or(0, |i| i + 1)..];
    let word = std::str::from_utf8(word).unwrap_or("");
    let next = after.first().copied().unwrap_or(b'\n');
    let is_big = text[at.start].is_ascii_uppercase();
    let has = |s: &str| memmem::find(before, s.as_bytes()).is_some();
    let ends = |s: &str| before.ends_with(s.as_bytes());
    let begins = |s: &str| before.trim_ascii_start().starts_with(s.as_bytes());
    // `:` of a type, not `::` of a path; `=` of a value, not `==`.
    let is_typed = next == b':' && after.get(1) != Some(&b':');
    let is_set = next == b'=' && after.get(1) != Some(&b'=');
    // After one of these stands a value, whatever the language.
    let is_value = matches!(word, "return" | "new" | "throw" | "else" | "await" | "yield" | "in" | "is" | "as" | "instanceof" | "goto" | "import" | "using" | "delete" | "sizeof" | "extends" | "implements" | "raise" | "and" | "or" | "not");

    match lang {
        Lang::Rust => {
            // `&mut Order` and `&'a mut Order` only name a type.
            let is_lent = || {
                let b = before[..before.len() - word.len()].trim_ascii_end();
                b.ends_with(b"&") || b[..b.len() - b.iter().rev().take_while(|b| is_letter(**b)).count()].ends_with(b"'")
            };
            matches!(word, "fn" | "struct" | "enum" | "union" | "trait" | "type" | "mod" | "const" | "static") || word == "mut" && !is_lent() || ends("macro_rules!")
                || (is_first || matches!(prev, b'{' | b',' | b']' | b')' | b'/') || word == "pub") && (is_typed || is_big && matches!(next, b',' | b'(' | b'{' | b'}' | b'=' | b'/' | b'#') || is_big && next.is_ascii_uppercase())
        }
        Lang::Swift => {
            matches!(word, "func" | "class" | "struct" | "enum" | "protocol" | "actor" | "typealias" | "associatedtype" | "let" | "var" | "case" | "macro") || prev == b'`'
                || matches!(prev, b',' | b'(') && ["case ", "indirect case", "let ", "var "].iter().any(|k| has(k))
                // A list of cases goes on in the next lines.
                || is_first && matches!(next, b',' | b'(' | b'=' | b'}' | b'/') | next.is_ascii_lowercase() && text[..line].trim_ascii_end().ends_with(b",")
        }
        Lang::Kotlin => matches!(word, "fun" | "class" | "interface" | "object" | "val" | "var" | "typealias") || matches!(prev, b'.' | b'>') && has("fun ") || (is_first || matches!(prev, b'{' | b',' | b'(')) && (is_big || matches!(next, b',' | b')')),
        Lang::Python => match prev {
            b'.' => (ends("self.") || ends("cls.")) && (is_set || is_typed || next == b','),
            _ => matches!(word, "def" | "class" | "type") || (is_first || matches!(prev, b',' | b';' | b'(')) && (is_set || is_typed || matches!(next, b',' | b')')),
        },
        Lang::Go => matches!(word, "func" | "type" | "const" | "var") || is_first || matches!(prev, b')' | b',' | b'(' | b'{' | b';'),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => match prev {
            b'.' => is_set && ["this.", "exports.", "prototype."].iter().any(|s| ends(s)),
            _ => {
                matches!(
                    word,
                    "function" | "class" | "interface" | "type" | "enum" | "const" | "let" | "var" | "namespace" | "module" | "async" | "static" | "get" | "set" | "public" | "private" | "protected" | "readonly"
                        | "abstract" | "override" | "declare" | "accessor"
                ) || (is_first || matches!(prev, b'{' | b',' | b'*' | b'#' | b';' | b'[' | b'}')) && matches!(next, b':' | b'(' | b'=' | b'?' | b',' | b';' | b'{' | b'}' | b'<' | b'!' | b']' | b'\n')
            }
        },
        Lang::Java | Lang::CSharp => !is_value && (is_first || is_letter(prev) || matches!(prev, b'>' | b']' | b',' | b'{' | b'?' | b'}' | b')')),
        Lang::C | Lang::Cpp => word == "using" || !is_value && (is_first || is_letter(prev) || ends("::") || (matches!(prev, b'>') && !ends("->")) || matches!(prev, b'*' | b'&' | b',' | b'{' | b'}' | b'(' | b']')),
        Lang::Ruby => matches!(word, "def" | "class" | "module" | "alias") || prev == b':' || prev == b'.' && begins("def ") || (is_first || prev == b',') && (is_set || next == b',') || begins("alias ") || ends("self.") && is_set,
        Lang::Php => match prev {
            b'$' => ["private", "public", "protected", "static", "var ", "readonly"].iter().any(|k| has(k)),
            _ => matches!(word, "function" | "class" | "interface" | "trait" | "enum" | "const" | "case" | "namespace") || ends("function &") || is_set && (has("const ") || is_first || prev == b','),
        },
        Lang::Bash => word == "function" || matches!(next, b'(' | b'=' | b'+') || word == "for",
        Lang::Other => std::str::from_utf8(before).is_ok_and(|b| kind_before(&format!("{b} "), b.len() + 1).is_some()),
    }
}
