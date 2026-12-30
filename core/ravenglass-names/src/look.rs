//! What is known about a name from the place where it is used.

use std::ops::Range;

use crate::define::{Parsed, Part, Step, is_letter};
use crate::{Definition, Kind, Lang};

/// A name somebody asks about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub name: String,
    /// The word itself; `name` may be another, if it was brought in under
    /// a name of its own.
    pub at: Range<usize>,
    pub lang: Lang,
    /// `Order` in `Order::pay`, `till` in `till.pay()`.
    pub of: Option<String>,
    /// It stands after a dot.
    pub is_member: bool,
    /// Of what it is inside of itself: `self.pay()`.
    pub is_own: bool,
    pub is_call: bool,
    pub is_type: bool,
    pub is_macro: bool,
    /// The types and modules around it, the closest first.
    pub within: Vec<String>,
    /// Types that what stands before the dot may have.
    pub types: Vec<String>,
    /// The words of the imports that bring it here: parts of a path.
    pub from: Vec<String>,
    /// It is defined right there.
    pub is_definition: bool,
    /// The definition, if it is a name of this function.
    pub local: Option<Definition>,
    /// Definitions of the name in this file, also those in a function, that
    /// other files don't see.
    pub here: Vec<Definition>,
}

const SELF: [&str; 8] = ["self", "Self", "this", "cls", "super", "static", "parent", "$this"];

/// A whole file, parsed. A long one takes as long as all the rest of an
/// answer, so whoever asks about it again keeps this.
#[derive(Clone)]
pub struct Syntax(Option<tree_sitter::Tree>);

impl Syntax {
    pub fn of(lang: Lang, text: &str) -> Syntax {
        Syntax(Parsed::new(lang, text).tree)
    }
}

/// What stands at `at`; `None`: no name does. `syntax`: of this very text.
pub fn look(lang: Lang, text: &str, syntax: &Syntax, at: usize) -> Option<Use> {
    let word = word(text, at)?;
    let file = Parsed { lang, text, tree: syntax.0.clone(), part: Part::All, steps: Default::default() };
    let table = lang.table();
    let way = file.way(&word);
    // A name may have more in it than letters: `@total`, `pay?`, `#secret`.
    let leaf = way.last().map(|s| s.node).filter(|n| table.names.contains(&n.kind()) && n.end_byte() - n.start_byte() <= 200);
    let place = leaf.map_or(word.clone(), |n| if n.kind() == "simple_symbol" { n.start_byte() + 1..n.end_byte() } else { n.byte_range() });
    let name = text.get(place.clone())?.to_string();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }

    let is_code = file.tree.is_none() || leaf.is_some() || way.iter().any(|s| matches!(s.node.kind(), "token_tree" | "ERROR"));
    let (before, after) = (&text[..place.start], text[place.end..].trim_start_matches([' ', '\t']));
    let receiver = if is_code { receiver(before) } else { Receiver::None };
    let is_own = matches!(&receiver, Receiver::Name(n) if SELF.contains(&n.as_str()));
    let definition = file.definition(&place).filter(|_| is_code);
    let mut found = Use {
        at: place.clone(),
        lang,
        of: match &receiver {
            Receiver::Name(n) if !is_own => Some(n.clone()),
            _ => None,
        },
        is_member: !matches!(receiver, Receiver::None),
        is_own,
        is_call: after.starts_with('(') || (lang == Lang::Rust && after.starts_with("::<")),
        is_type: leaf.is_some_and(|n| n.kind() == "type_identifier" || n.kind() == "constant") || name.starts_with(char::is_uppercase),
        is_macro: lang == Lang::Rust && after.starts_with('!') && !after.starts_with("!="),
        within: file.around(&way),
        types: vec![],
        from: vec![],
        is_definition: definition.is_some(),
        local: None,
        here: vec![],
        name,
    };
    if found.is_definition {
        found.local = definition.filter(|d| d.kind == Kind::Local);
        return Some(found);
    }

    // `x` of `a.x` is never the variable `x`.
    let is_variable = !found.is_member && lang != Lang::Php || leaf.is_some_and(|n| n.parent().is_some_and(|p| p.kind() == "variable_name"));
    if is_variable && is_code {
        found.local = file.local(&found.name, place.start);
    }
    match &receiver {
        Receiver::Name(of) if !is_own => {
            let known = file.local(of, place.start).or_else(|| file.definitions(of).into_iter().find(|d| matches!(d.kind, Kind::Field | Kind::Value)));
            found.types = known.map(|d| d.types).unwrap_or_default();
            if found.types.is_empty() {
                found.types = file.types_elsewhere(of);
            }
        }
        // `Order(1).pay()`, `Order::new().pay()`
        Receiver::Call(names) => found.types = names.clone(),
        _ => {}
    }
    file.imports(&mut found);
    if found.local.is_none() {
        found.here = file.definitions(&found.name);
        found.here.retain(|d| d.kind != Kind::Local);
    }
    Some(found)
}

/// The word around a place; one that ends there too.
fn word(text: &str, at: usize) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let is_in = |i: usize| bytes.get(i).is_some_and(|b| is_letter(*b) && *b != b'$');
    let at = if is_in(at) { at } else { at.checked_sub(1).filter(|i| is_in(*i))? };
    let start = (0..=at).rev().take_while(|i| is_in(*i)).last()?;
    let end = (at..bytes.len()).take_while(|i| is_in(*i)).last()? + 1;
    (text.is_char_boundary(start) && text.is_char_boundary(end)).then_some(start..end)
}

enum Receiver {
    None,
    Name(String),
    /// What comes out of a call, and the names in it.
    Call(Vec<String>),
    Unknown,
}

/// What a name is asked of: what stands before its dot.
fn receiver(before: &str) -> Receiver {
    let joined = before.trim_end();
    let Some(rest) = ["?.", "!!.", "!.", "::", "->", "."].iter().find_map(|d| joined.strip_suffix(d)) else { return Receiver::None };
    // `..x` is a range, `1.` a number, and `.one` of Swift a case of nobody.
    if rest.ends_with('.') || rest.is_empty() {
        return if rest.is_empty() { Receiver::Unknown } else { Receiver::None };
    }
    let bytes = rest.as_bytes();
    let name = |end: usize| {
        let start = (0..end).rev().take_while(|i| is_letter(bytes[*i])).last().unwrap_or(end);
        (start, rest.get(start..end).unwrap_or("").trim_start_matches('$').to_string())
    };
    let end = rest.trim_end_matches(['?', '!']).len();
    match bytes[end - 1] {
        b if is_letter(b) => Receiver::Name(name(end).1),
        b')' | b'>' | b']' => {
            // Back over what is in the brackets, to who was called.
            let mut names = Vec::new();
            let mut end = end;
            for _ in 0..4 {
                let Some(open) = opening(bytes, end) else { break };
                let (start, called) = name(open);
                if called.is_empty() {
                    break;
                }
                names.push(called);
                let Some(more) = rest[..start].strip_suffix("::").or_else(|| rest[..start].strip_suffix('.')) else { break };
                let (_, of) = name(more.len());
                if of.is_empty() {
                    end = more.len();
                    continue;
                }
                names.push(of);
                break;
            }
            names.retain(|n| n.starts_with(char::is_uppercase));
            Receiver::Call(names)
        }
        _ => Receiver::Unknown,
    }
}

/// The bracket that the one before `end` closes.
fn opening(bytes: &[u8], end: usize) -> Option<usize> {
    let mut depth = 0;
    for i in (0..end).rev().take(2000) {
        match bytes[i] {
            b')' | b']' => depth += 1,
            b'(' | b'[' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

impl Parsed<'_> {
    /// `|_, cx| cx.notify()`: nothing says here what `cx` is, but what has
    /// the same name in the same file is mostly of the same type.
    fn types_elsewhere(&self, name: &str) -> Vec<String> {
        let mut count: Vec<(usize, String)> = Vec::new();
        for t in self.definitions(name).into_iter().filter(|d| d.kind == Kind::Local).flat_map(|d| d.types) {
            match count.iter_mut().find(|c| c.1 == t) {
                Some(c) => c.0 += 1,
                None => count.push((1, t)),
            }
        }
        count.sort_by_key(|c| std::cmp::Reverse(c.0));
        count.into_iter().take(1).map(|c| c.1).collect()
    }

    /// The name `name` of the function around `at`.
    fn local(&self, name: &str, at: usize) -> Option<Definition> {
        let sees = |d: &Definition| d.scope.as_ref().is_some_and(|s| s.start <= at && at < s.end);
        let mut all: Vec<Definition> = self.definitions(name).into_iter().filter(|d| d.kind == Kind::Local && sees(d)).collect();
        // The one that is the closest around, and the last one before.
        all.sort_by_key(|d| (d.from > at, std::cmp::Reverse(d.scope.as_ref().map_or(0, |s| s.start)), std::cmp::Reverse(d.start)));
        all.into_iter().next()
    }

    fn around(&self, way: &[Step]) -> Vec<String> {
        let table = self.lang.table();
        let mut out: Vec<String> = Vec::new();
        for s in way.iter().rev().skip(1) {
            let name = if table.holders.contains(&s.node.kind()) {
                self.holder(s.node)
            } else if matches!(s.node.kind(), "method_declaration" | "function_definition") {
                // Go and C++ write a method outside of its type.
                self.type_of_method(s.node)
            } else {
                None
            };
            out.extend(name);
        }
        out
    }

    fn type_of_method(&self, n: tree_sitter::Node) -> Option<String> {
        if let Some(receiver) = n.child_by_field_name("receiver") {
            return self.first_type(receiver);
        }
        let mut d = n.child_by_field_name("declarator")?;
        while let Some(inner) = d.child_by_field_name("declarator") {
            d = inner;
        }
        let mut scope = None;
        while d.kind() == "qualified_identifier" {
            scope = d.child_by_field_name("scope");
            d = d.child_by_field_name("name")?;
        }
        scope.map(|s| self.text_of(s).to_string())
    }

    /// The imports that have to do with a name: their words are parts of the
    /// path to it, and it may have another name there.
    fn imports(&self, found: &mut Use) {
        let Some(tree) = &self.tree else { return };
        let table = self.lang.table();
        let root = tree.root_node();
        let mut cursor = root.walk();
        let asked = [Some(found.name.clone()), found.of.clone()];
        let split = |t: &str| t.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
        for n in root.children(&mut cursor).filter(|n| table.imports.contains(&n.kind())) {
            let words = split(self.text_of(n));
            let is_all = n.kind() == "preproc_include";
            if !is_all && !asked.iter().flatten().any(|a| words.iter().any(|w| w == a)) {
                continue;
            }
            // `copy as copied`
            let mut stack = vec![n];
            while let Some(n) = stack.pop() {
                if n.child_by_field_name("alias").is_some_and(|a| self.text_of(a) == found.name)
                    && let Some(real) = n.child_by_field_name("name").or_else(|| n.child_by_field_name("path"))
                    && let Some(real) = split(self.text_of(real)).pop()
                {
                    found.name = real;
                }
                stack.extend((0..n.named_child_count() as u32).filter_map(|c| n.named_child(c)));
            }
            found.from.extend(words);
        }
        found.from.retain(|w| w.len() > 1 && !matches!(w.as_str(), "use" | "import" | "from" | "export" | "include" | "using" | "as" | "pub" | "crate" | "super" | "self" | "index" | "mod" | "default" | "type"));
        found.from.sort();
        found.from.dedup();
    }
}
