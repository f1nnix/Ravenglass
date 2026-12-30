//! Whether a name at some place of a file is being defined there.
//!
//! The way from the root of the syntax tree to the name says it: through the
//! patterns it stands in to what defines it, and on to the function, the type
//! or the module that is in. Only the places where the name is written are
//! looked at, so it takes no longer than to parse the file.

use std::cell::Cell;
use std::ops::Range;

use memchr::memmem;
use tree_sitter::{Node, Parser, Tree};

use crate::languages::{Lang, Table};
use crate::{Definition, Kind, part, plain};

/// A node on the way down, and the field of its parent it is in.
#[derive(Clone, Copy)]
pub(crate) struct Step<'a> {
    pub node: Node<'a>,
    pub field: Option<&'static str>,
}

pub(crate) struct Parsed<'a> {
    pub lang: Lang,
    pub text: &'a str,
    pub tree: Option<Tree>,
    pub part: Part,
    /// How many nodes were gone through on all the ways so far.
    pub steps: Cell<usize>,
}

/// How much of the file is parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    All,
    Some,
    /// There was nothing worth it.
    Nothing,
}

/// Longer files are data, or made by a program: nobody waits for them.
const MOST: usize = 2 << 20;
const SHORT: usize = 8 << 10;
/// Real code, a long minified file too, needs far less. Thousands of brackets
/// in each other would need the square of their number.
const MOST_STEPS: usize = 4_000_000;
/// It takes ten milliseconds to parse all of it.
pub(crate) const LONG: usize = 200 << 10;

impl<'a> Parsed<'a> {
    pub fn new(lang: Lang, text: &'a str) -> Parsed<'a> {
        Parsed { lang, text, tree: Self::parse(lang, text, &[]), part: Part::All, steps: Cell::default() }
    }

    /// Only as much as says what is at `places`.
    pub fn only(lang: Lang, text: &'a str, places: &[usize]) -> Parsed<'a> {
        // A short file is parsed before its lines are looked at.
        if text.len() < SHORT || lang == Lang::Other {
            return Parsed::new(lang, text);
        }
        match part::around(lang, text, places) {
            Some(parts) if parts.is_empty() => return Parsed { lang, text, tree: None, part: Part::Nothing, steps: Cell::default() },
            Some(parts) => {
                if let Some(tree) = Self::parse(lang, text, &parts) {
                    let is_right = !tree.root_node().has_error();
                    let file = Parsed { lang, text, tree: Some(tree), part: Part::Some, steps: Cell::default() };
                    // In a very long file it is enough if what wasn't
                    // understood isn't on the way to these places.
                    if is_right || text.len() >= LONG && places.iter().all(|at| !file.way(&(*at..*at + 1)).iter().any(|s| s.node.is_error())) {
                        return file;
                    }
                }
            }
            None => {}
        }
        Parsed::new(lang, text)
    }

    /// `parts`: none for all of it.
    fn parse(lang: Lang, text: &str, parts: &[tree_sitter::Range]) -> Option<Tree> {
        let mut parser = Parser::new();
        parser.set_language(&lang.parser().filter(|_| text.len() <= MOST)?).ok()?;
        parser.set_included_ranges(parts).ok()?;
        parser.parse(text, None)
    }

    /// The way from the root to the smallest node that has all of `at`. There
    /// is none if so many were asked for that nobody would wait for more.
    pub fn way(&self, at: &Range<usize>) -> Vec<Step<'_>> {
        let Some(tree) = self.tree.as_ref().filter(|_| self.steps.get() < MOST_STEPS) else { return vec![] };
        let mut steps = 1;
        let mut cursor = tree.walk();
        let mut way = vec![Step { node: cursor.node(), field: None }];
        while cursor.goto_first_child_for_byte(at.start).is_some() {
            // Nodes that are there but have no text come before the one that has it.
            while cursor.node().end_byte() <= at.start && cursor.goto_next_sibling() {
                steps += 1;
            }
            steps += 1;
            let node = cursor.node();
            if node.start_byte() > at.start || node.end_byte() < at.end {
                break;
            }
            // A word that is a keyword elsewhere is a leaf of its own in the name.
            if node.is_named() {
                way.push(Step { node, field: cursor.field_name() });
            }
        }
        self.steps.set(self.steps.get() + steps);
        way
    }

    pub fn text_of(&self, n: Node) -> &'a str {
        self.text.get(n.byte_range()).unwrap_or("")
    }

    /// Every place in the file where `name` is defined.
    pub fn definitions(&self, name: &str) -> Vec<Definition> {
        if self.part == Part::Nothing {
            return vec![];
        }
        let mut found: Vec<Definition> = places(self.text.as_bytes(), name).filter_map(|at| self.definition(&at)).collect();
        if self.lang.table().first {
            keep_first(&mut found);
        }
        // `this.a = …` in the constructor, and once more elsewhere.
        let mut fields = Vec::new();
        found.retain(|d| {
            let again = d.is_set && fields.contains(&d.within);
            if d.kind == Kind::Field {
                fields.push(d.within.clone());
            }
            !again
        });
        found
    }

    /// The name at `at`, if that is where it is defined.
    pub fn definition(&self, at: &Range<usize>) -> Option<Definition> {
        let way = self.way(at);
        let table = self.lang.table();
        let Some(leaf) = way.last().filter(|_| self.tree.is_some()) else { return self.by_the_word_before(at) };
        // `:total` is the name `total`.
        if !table.names.contains(&leaf.node.kind()) || leaf.node.end_byte() != at.end {
            return None;
        }
        // What a macro is given, and what the parser didn't understand.
        if way.iter().rev().take(4).any(|s| matches!(s.node.kind(), "token_tree" | "ERROR")) {
            return self.by_the_word_before(at).or_else(|| self.made(table, &way, at));
        }
        self.made(table, &way, at)
    }

    fn by_the_word_before(&self, at: &Range<usize>) -> Option<Definition> {
        let kind = plain::kind_before(self.text, at.start)?;
        Some(Definition { start: at.start, end: at.end, kind, within: None, has_body: true, scope: None, from: 0, types: vec![], is_set: false })
    }

    fn made(&self, table: &Table, way: &[Step], at: &Range<usize>) -> Option<Definition> {
        let mut i = way.len() - 1;
        let (mut is_function, mut in_parentheses, mut own) = (false, false, None);
        let (kind, is_set) = loop {
            if i == 0 {
                return None;
            }
            let (child, parent) = (way[i], way[i - 1].node);
            if let Some(kind) = maker(table, parent, child) {
                break (kind, false);
            }
            if let Some(kind) = self.set(way, i) {
                break (kind, true);
            }
            let kind = parent.kind();
            if !table.steps.iter().any(|(n, f)| *n == kind && (*f == "*" || *f == child.field.unwrap_or(""))) {
                return None;
            }
            match kind {
                "function_declarator" if !in_parentheses => is_function = true,
                "parenthesized_declarator" => in_parentheses = true,
                "qualified_identifier" => own = own.or_else(|| parent.child_by_field_name("scope").map(|s| self.text_of(s).to_string())),
                _ => {}
            }
            i -= 1;
        };
        let maker = way[i - 1].node;
        if !self.is_right(way, i, at) {
            return None;
        }
        // What it is in, the closest first.
        let around = &way[..i - 1];
        let mut within = None;
        let mut in_function = false;
        for s in around.iter().rev() {
            if table.functions.contains(&s.node.kind()) {
                in_function = true;
                break;
            }
            if table.holders.contains(&s.node.kind())
                && let Some(name) = self.holder(s.node)
            {
                within = Some(name);
                break;
            }
        }
        let is_member = within.is_some() && !around.iter().rev().find(|s| table.holders.contains(&s.node.kind())).is_some_and(|s| matches!(s.node.kind(), "mod_item" | "namespace_definition" | "internal_module"));
        let mut kind = match kind {
            Kind::Field if is_function => Kind::Function,
            Kind::Value if is_function && !in_function => Kind::Function,
            Kind::Value if in_function => Kind::Local,
            Kind::Value if is_member => Kind::Field,
            k => k,
        };
        let is_script = self.lang.family() == Lang::JavaScript.family();
        if is_script && matches!(maker.kind(), "pair" | "method_definition") && around.last().is_some_and(|s| s.node.kind() == "object") {
            // An object that is a constant is a holder too.
            in_function = false;
            within = around.iter().rev().find(|s| s.node.kind() == "variable_declarator").and_then(|s| s.node.child_by_field_name("name")).map(|n| self.text_of(n).to_string());
        } else if kind == Kind::Field && within.is_none() {
            // `self.total = 1` is in a function of the type.
            within = around.iter().rev().filter(|s| table.holders.contains(&s.node.kind())).find_map(|s| self.holder(s.node));
        }
        // `const pay = () => 1`
        if is_script && kind == Kind::Value && maker.child_by_field_name("value").is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression")) {
            kind = Kind::Function;
        }
        if in_function && !matches!(kind, Kind::Field | Kind::Case) {
            kind = Kind::Local;
        }
        // `constructor(private till: Till)`
        if maker.kind() == "required_parameter" && maker.named_child(0).is_some_and(|c| matches!(c.kind(), "accessibility_modifier" | "readonly" | "override_modifier")) {
            kind = Kind::Field;
            within = around.iter().rev().filter(|s| table.holders.contains(&s.node.kind())).find_map(|s| self.holder(s.node));
        }
        // The parameters of a record are its fields.
        if kind == Kind::Local && around.iter().rev().take(3).any(|s| s.node.kind() == "record_declaration") && matches!(maker.kind(), "parameter" | "formal_parameter") {
            kind = Kind::Field;
        }
        if maker.kind() == "method_declaration"
            && let Some(receiver) = maker.child_by_field_name("receiver")
        {
            within = self.first_type(receiver);
        }
        // `fun String.shout()`
        if self.lang == Lang::Kotlin
            && kind == Kind::Function
            && let Some(of) = way[i].node.prev_named_sibling().filter(|n| n.kind() == "user_type")
        {
            within = Some(last_part(self.text_of(of)));
        }
        let name = &self.text[at.clone()];
        if let Some(own) = own {
            within = own.rsplit("::").next().map(str::to_string);
        }
        // What makes an object is found by the type it makes.
        if kind == Kind::Function && within.as_deref() == Some(name) && !matches!(self.lang, Lang::Go) {
            return None;
        }
        let scope = (kind == Kind::Local).then(|| self.scope(table, way, i)).flatten();
        let from = match maker.kind() {
            k if table.after.contains(&k) => maker.end_byte(),
            "if_statement" | "guard_statement" | "while_statement" if self.lang == Lang::Swift => end_of_condition(maker, way[i].node),
            _ => at.start,
        };
        let from = if maker.kind().contains("function") { scope.as_ref().map_or(from, |s| s.start) } else { from };
        let bodies = ["body", "definition", "computed_value", "value", "default_value"];
        let has_body = match maker.kind() {
            "function_signature_item" | "protocol_function_declaration" | "protocol_property_declaration" | "method_elem" | "function_signature" | "method_signature"
            | "abstract_method_signature" | "associated_type" => false,
            "declaration" => !is_function && !self.text_of(maker).starts_with("extern"),
            "field_declaration" => !is_function,
            "mod_item" | "method_declaration" | "struct_specifier" | "union_specifier" | "class_specifier" | "enum_specifier" => bodies.iter().any(|b| maker.child_by_field_name(b).is_some()),
            _ => true,
        };
        // `struct order *o` only uses it.
        if !has_body && maker.kind().ends_with("_specifier") {
            return None;
        }
        let types = if matches!(kind, Kind::Local | Kind::Field | Kind::Value) { self.types(maker, at) } else { vec![] };
        Some(Definition { start: at.start, end: at.end, kind, within, has_body, scope, from, types, is_set })
    }

    /// Setting something is defining it, where there is no other way to:
    /// `self.total = 1`, `exports.pay = …`; and what an object is made with.
    fn set(&self, way: &[Step], i: usize) -> Option<Kind> {
        let (child, parent) = (way[i], way[i - 1].node);
        let above = |n: usize| i.checked_sub(n).map(|k| way[k]);
        match (self.lang, parent.kind()) {
            (Lang::Python, "attribute") if child.field == Some("attribute") => {
                let of = parent.child_by_field_name("object").map(|o| self.text_of(o));
                let mut k = i - 1;
                while k > 0 && matches!(way[k - 1].node.kind(), "pattern_list" | "tuple_pattern") {
                    k -= 1;
                }
                (matches!(of, Some("self" | "cls")) && k > 0 && way[k - 1].node.kind() == "assignment" && way[k].field == Some("left")).then_some(Kind::Field)
            }
            (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, "member_expression") if child.field == Some("property") => {
                let up = above(2).filter(|s| s.node.kind() == "assignment_expression")?;
                if way[i - 1].field != Some("left") {
                    return None;
                }
                let of = parent.child_by_field_name("object").map(|o| self.text_of(o))?;
                let is_code = up.node.child_by_field_name("right").is_some_and(|r| matches!(r.kind(), "function_expression" | "arrow_function"));
                match of {
                    "this" => Some(Kind::Field),
                    "exports" | "module.exports" => Some(if is_code { Kind::Function } else { Kind::Value }),
                    _ if of.ends_with(".prototype") && is_code => Some(Kind::Function),
                    _ => None,
                }
            }
            (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, "pair") if child.field == Some("key") => {
                if parent.child_by_field_name("value").is_some_and(|v| matches!(v.kind(), "function_expression" | "arrow_function")) {
                    return Some(Kind::Function);
                }
                // Of a constant, not of what is handed to a function.
                let up = way[..i - 1].iter().rev().find(|s| !matches!(s.node.kind(), "pair" | "object" | "as_expression" | "satisfies_expression" | "parenthesized_expression"))?;
                (up.node.kind() == "variable_declarator").then_some(Kind::Field)
            }
            (Lang::Ruby, "assignment") if child.node.kind() == "instance_variable" => Some(Kind::Field),
            (Lang::Ruby, "argument_list") if child.node.kind() == "simple_symbol" => {
                let call = above(2)?.node;
                match self.text_of(call.child_by_field_name("method")?) {
                    "attr_reader" | "attr_accessor" | "attr_writer" | "attribute" => Some(Kind::Field),
                    "define_method" | "scope" | "has_many" | "has_one" | "belongs_to" | "delegate" | "let" | "subject" => Some(Kind::Function),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// What the tables can't say.
    fn is_right(&self, way: &[Step], i: usize, at: &Range<usize>) -> bool {
        let (leaf, maker) = (way[way.len() - 1].node, way[i - 1].node);
        let before = |c: char| self.text[..at.start].trim_end().ends_with(c);
        match self.lang {
            // `x` of `Three { x: y }` is a field.
            Lang::Rust if leaf.kind() == "field_identifier" && way[way.len() - 2].node.kind() == "field_pattern" => false,
            // `None` in a pattern is a case, not a new name.
            Lang::Rust => !(matches!(maker.kind(), "match_arm" | "let_declaration" | "let_condition" | "for_expression") && self.text[at.clone()].starts_with(char::is_uppercase)),
            Lang::Swift => {
                let is_pattern = maker.kind() == "switch_entry" || way[i].field == Some("condition");
                let has_let = |n: Node| (0..n.child_count() as u32).filter_map(|c| n.child(c)).any(|c| c.kind() == "value_binding_pattern");
                // `.some(let x)`: the case is no new name either.
                !before('.') && (!is_pattern || (way[i].node.kind() != "simple_identifier" && way[i - 1..].iter().any(|s| has_let(s.node))))
            }
            // `foreach ($all as $k => $v)`, `const MOST = 1`: the first is one, the other isn't.
            Lang::Php if maker.kind() == "foreach_statement" => way[i].node.prev_named_sibling().is_some(),
            Lang::Php if maker.kind() == "const_element" => way[i].node.prev_named_sibling().is_none(),
            Lang::CSharp if maker.kind() == "variable_declarator" => way[i].field.is_some() || way[i].node.kind() == "tuple_pattern",
            // The name comes before its type and its value.
            Lang::Kotlin if way[i].field.is_none() && leaf.id() == way[i].node.id() => leaf.prev_named_sibling().is_none_or(|p| p.kind() != "identifier"),
            // The class of a pattern.
            Lang::Python if way.iter().any(|s| s.node.kind() == "class_pattern") => way[way.len() - 3].node.kind() != "class_pattern" || way[way.len() - 2].node.kind() == "case_pattern",
            Lang::Python if maker.kind() == "with_statement" || maker.kind() == "except_clause" => way[i..].iter().any(|s| s.field == Some("alias")),
            _ => true,
        }
    }

    /// The name of a type or a module.
    pub fn holder(&self, n: Node) -> Option<String> {
        match n.kind() {
            "impl_item" => self.first_type(n.child_by_field_name("type")?),
            "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier" => match n.child_by_field_name("name") {
                Some(name) => Some(last_part(self.text_of(name))),
                // `typedef struct { … } name;`
                None => n.parent().filter(|p| p.kind() == "type_definition").and_then(|p| p.child_by_field_name("declarator")).map(|d| self.text_of(d).to_string()),
            },
            _ => n.child_by_field_name("name").map(|name| last_part(self.text_of(name))),
        }
    }

    /// `Order` of `&'a mut Order<T>`.
    pub fn first_type(&self, n: Node) -> Option<String> {
        let mut last = None;
        let mut stack = vec![n];
        while let Some(n) = stack.pop() {
            match n.kind() {
                "type_identifier" => return Some(self.text_of(n).to_string()),
                "scoped_type_identifier" => return n.child_by_field_name("name").map(|n| self.text_of(n).to_string()),
                "primitive_type" => last = last.or_else(|| Some(self.text_of(n).to_string())),
                "lifetime" | "type_arguments" => {}
                _ => stack.extend((0..n.named_child_count() as u32).rev().filter_map(|c| n.named_child(c))),
            }
        }
        last
    }

    fn scope(&self, table: &Table, way: &[Step], i: usize) -> Option<Range<usize>> {
        let maker = way[i - 1].node.kind();
        // A function's own name is seen outside of it.
        let own = maker.contains("function") && way[i].field == Some("name") || maker.contains("class") || maker.contains("struct_") || maker.contains("enum_");
        let around = &way[..if own { i - 1 } else { i }];
        around.iter().rev().find(|s| table.scopes.contains(&s.node.kind())).map(|s| s.node.byte_range())
    }

    /// Names of types where something is declared: in its type, or in what it
    /// is first set to.
    fn types(&self, maker: Node, name: &Range<usize>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut add = |t: &str| {
            if out.len() < 6 && !out.iter().any(|x| x == t) {
                out.push(t.into());
            }
        };
        // The type of a field stands beside its declarator.
        let whole = if maker.kind() == "variable_declarator" { maker.parent().unwrap_or(maker) } else { maker };
        let mut stack = vec![whole];
        let mut seen = 0;
        while let Some(n) = stack.pop() {
            seen += 1;
            if seen > 200 {
                break;
            }
            let kind = n.kind();
            let is_name = n.named_child_count() == 0 && (kind.contains("identifier") || matches!(kind, "constant" | "name"));
            if is_name && n.byte_range() != *name {
                let t = self.text_of(n);
                if kind == "type_identifier" || t.starts_with(|c: char| c.is_uppercase()) && t.contains(|c: char| c.is_lowercase()) {
                    add(t);
                }
            }
            if !matches!(kind, "block" | "statements" | "statement_block" | "compound_statement" | "function_body" | "class_body" | "computed_property" | "lambda_literal") {
                stack.extend((0..n.named_child_count() as u32).rev().filter_map(|c| n.named_child(c)));
            }
        }
        out
    }
}

fn last_part(name: &str) -> String {
    name.rsplit(['.', ':', '\\']).next().unwrap_or(name).trim().to_string()
}

fn maker(table: &Table, parent: Node, child: Step) -> Option<Kind> {
    let kind = parent.kind();
    let fits = |field: &str| match field {
        "*" => true,
        "variable" if child.field.is_none() => matches!(child.node.kind(), "variable_declaration" | "multi_variable_declaration"),
        f => child.field.unwrap_or("") == f,
    };
    table.makers.iter().find(|(n, f, _)| *n == kind && fits(f)).map(|m| m.2)
}

/// In `if let x = x, x > 1 {` the new `x` is there after the comma.
fn end_of_condition(maker: Node, name: Node) -> usize {
    let mut next = name.next_sibling();
    while let Some(n) = next {
        if matches!(n.kind(), "," | "{" | "else" | "statements") {
            return n.start_byte();
        }
        next = n.next_sibling();
    }
    maker.end_byte()
}

/// The first time each variable is set: in its function, or in its type.
fn keep_first(found: &mut Vec<Definition>) {
    let mut seen = Vec::new();
    found.retain(|d| {
        if !matches!(d.kind, Kind::Local | Kind::Value | Kind::Field) {
            return true;
        }
        let key = (d.kind, d.within.clone(), d.scope.clone());
        let is_new = !seen.contains(&key);
        if is_new {
            seen.push(key);
        }
        is_new
    });
}

pub(crate) fn is_letter(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
}

/// Where the whole word is written.
pub(crate) fn places<'t>(text: &'t [u8], name: &str) -> impl Iterator<Item = Range<usize>> + 't {
    let name = name.as_bytes().to_vec();
    let len = name.len();
    // `$` begins a word in PHP, and is a letter in JavaScript.
    let begins = name.first().is_some_and(|b| is_letter(*b));
    let ends = name.last().is_some_and(|b| is_letter(*b));
    let found: Vec<usize> = if len == 0 { vec![] } else { memmem::find_iter(text, &name).collect() };
    found.into_iter().map(move |i| i..i + len).filter(move |r| {
        let before = r.start.checked_sub(1).map(|i| text[i]);
        let after = text.get(r.end);
        (!begins || before.is_none_or(|b| !is_letter(b) || b == b'$')) && (!ends || after.is_none_or(|b| !is_letter(*b)))
    })
}
