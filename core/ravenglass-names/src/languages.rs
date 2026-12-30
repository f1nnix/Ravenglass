//! The languages, and how each of them says that a name is defined.
//!
//! The parsers name their nodes each in their own way, so every language has
//! a table: which nodes are names, through which nodes a name belongs to what
//! defines it (patterns, C's declarators), and what defines.

use tree_sitter::Language;

use crate::Kind;
use Kind::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    Swift,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    Kotlin,
    C,
    Cpp,
    Ruby,
    Php,
    CSharp,
    Bash,
    /// Code without a parser here: only the word before a name tells.
    Other,
}

/// A node, the field its child is in (`""`: none, `*`: any), and what the
/// name is then.
type Maker = (&'static str, &'static str, Kind);

pub(crate) struct Table {
    pub names: &'static [&'static str],
    /// Nodes between a name and its maker, and the field that leads there.
    pub steps: &'static [(&'static str, &'static str)],
    pub makers: &'static [Maker],
    /// Makers whose name is there only after them: `let x = x + 1`.
    pub after: &'static [&'static str],
    /// What has members: types, modules.
    pub holders: &'static [&'static str],
    /// What is defined in one of these is seen only there.
    pub functions: &'static [&'static str],
    /// How far a name of a function is seen.
    pub scopes: &'static [&'static str],
    /// What brings names in from other files.
    pub imports: &'static [&'static str],
    /// A variable has no declaration: the first time it is set is one.
    pub first: bool,
    /// A member is called without saying whose it is.
    pub bare: bool,
}

const NONE: Table = Table { names: &[], steps: &[], makers: &[], after: &[], holders: &[], functions: &[], scopes: &[], imports: &[], first: false, bare: true };

static RUST: Table = Table {
    names: &["identifier", "type_identifier", "field_identifier", "shorthand_field_identifier"],
    steps: &[
        ("tuple_pattern", ""),
        ("tuple_struct_pattern", ""),
        ("struct_pattern", ""),
        ("field_pattern", "pattern"),
        ("field_pattern", "name"),
        ("mut_pattern", ""),
        ("ref_pattern", ""),
        ("reference_pattern", ""),
        ("or_pattern", ""),
        ("slice_pattern", ""),
        ("captured_pattern", ""),
        ("match_pattern", ""),
    ],
    makers: &[
        ("function_item", "name", Function),
        ("function_signature_item", "name", Function),
        ("struct_item", "name", Type),
        ("enum_item", "name", Type),
        ("union_item", "name", Type),
        ("trait_item", "name", Type),
        ("type_item", "name", Type),
        ("associated_type", "name", Type),
        ("mod_item", "name", Module),
        ("macro_definition", "name", Macro),
        ("const_item", "name", Value),
        ("static_item", "name", Value),
        ("enum_variant", "name", Case),
        ("field_declaration", "name", Field),
        ("type_parameter", "name", Local),
        ("const_parameter", "name", Local),
        ("parameter", "pattern", Local),
        ("closure_parameters", "", Local),
        ("let_declaration", "pattern", Local),
        ("let_condition", "pattern", Local),
        ("for_expression", "pattern", Local),
        ("match_arm", "pattern", Local),
    ],
    after: &["let_declaration", "let_condition"],
    holders: &["impl_item", "trait_item", "struct_item", "enum_item", "union_item", "mod_item"],
    functions: &["function_item", "closure_expression"],
    scopes: &[
        "source_file", "block", "function_item", "function_signature_item", "closure_expression", "for_expression", "match_arm", "if_expression",
        "while_expression", "impl_item", "trait_item", "struct_item", "enum_item", "union_item", "type_item",
    ],
    imports: &["use_declaration"],
    first: false,
    bare: false,
};

static SWIFT: Table = Table {
    names: &["simple_identifier", "type_identifier"],
    steps: &[("pattern", "*"), ("switch_pattern", "")],
    makers: &[
        ("class_declaration", "name", Type),
        ("protocol_declaration", "name", Type),
        ("typealias_declaration", "name", Type),
        ("associatedtype_declaration", "name", Type),
        ("function_declaration", "name", Function),
        ("protocol_function_declaration", "name", Function),
        ("macro_declaration", "", Macro),
        ("enum_entry", "name", Case),
        ("property_declaration", "name", Value),
        ("protocol_property_declaration", "name", Field),
        ("parameter", "name", Local),
        ("lambda_parameter", "name", Local),
        ("type_parameter", "", Local),
        ("if_statement", "bound_identifier", Local),
        ("guard_statement", "bound_identifier", Local),
        ("while_statement", "bound_identifier", Local),
        ("if_statement", "condition", Local),
        ("guard_statement", "condition", Local),
        ("while_statement", "condition", Local),
        ("for_statement", "item", Local),
        ("catch_block", "error", Local),
        ("switch_entry", "", Local),
        ("computed_setter", "", Local),
    ],
    after: &["property_declaration"],
    holders: &["class_declaration", "protocol_declaration"],
    functions: &["function_declaration", "init_declaration", "deinit_declaration", "subscript_declaration", "lambda_literal", "computed_property", "willset_didset_block"],
    scopes: &[
        "source_file", "statements", "function_declaration", "protocol_function_declaration", "init_declaration", "subscript_declaration", "lambda_literal",
        "if_statement", "while_statement", "for_statement", "catch_block", "switch_entry", "computed_setter", "computed_property", "class_declaration",
        "macro_declaration", "typealias_declaration",
    ],
    imports: &["import_declaration"],
    first: false,
    bare: true,
};

const SCRIPT_MAKERS: &[Maker] = &[
    ("function_declaration", "name", Function),
    ("generator_function_declaration", "name", Function),
    ("function_signature", "name", Function),
    ("class_declaration", "name", Type),
    ("abstract_class_declaration", "name", Type),
    ("interface_declaration", "name", Type),
    ("type_alias_declaration", "name", Type),
    ("enum_declaration", "name", Type),
    ("internal_module", "name", Module),
    ("method_definition", "name", Function),
    ("method_signature", "name", Function),
    ("abstract_method_signature", "name", Function),
    ("public_field_definition", "name", Field),
    ("field_definition", "property", Field),
    ("property_signature", "name", Field),
    ("enum_body", "name", Case),
    ("enum_assignment", "name", Case),
    ("variable_declarator", "name", Value),
    ("required_parameter", "pattern", Local),
    ("optional_parameter", "pattern", Local),
    ("formal_parameters", "", Local),
    ("arrow_function", "parameter", Local),
    ("for_in_statement", "left", Local),
    ("catch_clause", "parameter", Local),
    ("type_parameter", "name", Local),
];

static SCRIPT: Table = Table {
    names: &["identifier", "type_identifier", "property_identifier", "private_property_identifier", "shorthand_property_identifier_pattern"],
    steps: &[
        ("object_pattern", ""),
        ("array_pattern", ""),
        ("pair_pattern", "value"),
        ("rest_pattern", ""),
        ("assignment_pattern", "left"),
        ("object_assignment_pattern", "left"),
    ],
    makers: SCRIPT_MAKERS,
    after: &[],
    holders: &["class_declaration", "abstract_class_declaration", "class", "interface_declaration", "enum_declaration", "internal_module", "type_alias_declaration"],
    functions: &["function_declaration", "generator_function_declaration", "function_expression", "generator_function", "arrow_function", "method_definition"],
    scopes: &[
        "program", "statement_block", "function_declaration", "generator_function_declaration", "function_expression", "generator_function", "arrow_function",
        "method_definition", "method_signature", "function_signature", "for_statement", "for_in_statement", "catch_clause", "class_declaration",
        "abstract_class_declaration", "interface_declaration", "type_alias_declaration",
    ],
    imports: &["import_statement", "export_statement"],
    first: false,
    bare: false,
};

static PYTHON: Table = Table {
    names: &["identifier"],
    steps: &[
        ("pattern_list", ""),
        ("tuple_pattern", ""),
        ("list_pattern", ""),
        ("list_splat_pattern", ""),
        ("dictionary_splat_pattern", ""),
        ("splat_pattern", ""),
        ("dict_pattern", "value"),
        ("class_pattern", ""),
        ("case_pattern", ""),
        ("dotted_name", ""),
        ("as_pattern_target", ""),
        ("as_pattern", "alias"),
        ("with_item", "value"),
        ("with_clause", ""),
        ("typed_parameter", ""),
        ("default_parameter", "name"),
        ("typed_default_parameter", "name"),
        ("type", ""),
    ],
    makers: &[
        ("function_definition", "name", Function),
        ("class_definition", "name", Type),
        ("type_alias_statement", "left", Type),
        ("assignment", "left", Value),
        ("named_expression", "name", Local),
        ("parameters", "", Local),
        ("lambda_parameters", "", Local),
        ("for_statement", "left", Local),
        ("for_in_clause", "left", Local),
        ("with_statement", "", Local),
        ("except_clause", "value", Local),
        ("case_clause", "", Local),
    ],
    after: &[],
    holders: &["class_definition"],
    functions: &["function_definition", "lambda"],
    scopes: &["module", "function_definition", "lambda", "list_comprehension", "dictionary_comprehension", "set_comprehension", "generator_expression"],
    imports: &["import_statement", "import_from_statement"],
    first: true,
    bare: false,
};

static GO: Table = Table {
    names: &["identifier", "type_identifier", "field_identifier"],
    steps: &[("expression_list", "")],
    makers: &[
        ("function_declaration", "name", Function),
        ("method_declaration", "name", Function),
        ("method_elem", "name", Function),
        ("type_spec", "name", Type),
        ("type_alias", "name", Type),
        ("const_spec", "name", Value),
        ("var_spec", "name", Value),
        ("field_declaration", "name", Field),
        ("parameter_declaration", "name", Local),
        ("variadic_parameter_declaration", "name", Local),
        ("type_parameter_declaration", "name", Local),
        ("short_var_declaration", "left", Local),
        ("range_clause", "left", Local),
        ("type_switch_statement", "alias", Local),
        ("receive_statement", "left", Local),
    ],
    after: &["short_var_declaration", "var_spec"],
    holders: &["type_spec"],
    functions: &["function_declaration", "method_declaration", "func_literal"],
    scopes: &[
        "source_file", "block", "function_declaration", "method_declaration", "func_literal", "for_statement", "if_statement", "expression_switch_statement",
        "type_switch_statement", "communication_case", "type_case", "expression_case", "type_declaration",
    ],
    imports: &["import_declaration"],
    first: false,
    bare: false,
};

static JAVA: Table = Table {
    names: &["identifier", "type_identifier"],
    steps: &[("inferred_parameters", "")],
    makers: &[
        ("class_declaration", "name", Type),
        ("interface_declaration", "name", Type),
        ("enum_declaration", "name", Type),
        ("record_declaration", "name", Type),
        ("annotation_type_declaration", "name", Type),
        ("method_declaration", "name", Function),
        ("annotation_type_element_declaration", "name", Function),
        ("enum_constant", "name", Case),
        ("variable_declarator", "name", Value),
        ("formal_parameter", "name", Local),
        ("enhanced_for_statement", "name", Local),
        ("resource", "name", Local),
        ("catch_formal_parameter", "name", Local),
        ("lambda_expression", "parameters", Local),
        ("instanceof_expression", "name", Local),
        ("type_parameter", "", Local),
    ],
    after: &[],
    holders: &["class_declaration", "interface_declaration", "enum_declaration", "record_declaration", "annotation_type_declaration"],
    functions: &["method_declaration", "constructor_declaration", "lambda_expression", "static_initializer"],
    scopes: &[
        "program", "block", "constructor_body", "method_declaration", "constructor_declaration", "lambda_expression", "for_statement", "enhanced_for_statement",
        "try_with_resources_statement", "catch_clause", "class_declaration", "interface_declaration", "record_declaration",
    ],
    imports: &["import_declaration"],
    first: false,
    bare: true,
};

static KOTLIN: Table = Table {
    names: &["identifier"],
    steps: &[("variable_declaration", ""), ("multi_variable_declaration", "")],
    makers: &[
        ("class_declaration", "name", Type),
        ("object_declaration", "name", Type),
        ("type_alias", "*", Type),
        ("function_declaration", "name", Function),
        ("property_declaration", "variable", Value),
        ("class_parameter", "", Field),
        ("enum_entry", "", Case),
        ("parameter", "", Local),
        ("for_statement", "variable", Local),
        ("lambda_parameters", "variable", Local),
        ("when_subject", "variable", Local),
        ("catch_block", "", Local),
        ("type_parameter", "", Local),
    ],
    after: &["property_declaration"],
    holders: &["class_declaration", "object_declaration"],
    functions: &["function_declaration", "secondary_constructor", "anonymous_initializer", "lambda_literal", "anonymous_function", "getter", "setter"],
    scopes: &[
        "source_file", "block", "function_declaration", "secondary_constructor", "anonymous_initializer", "lambda_literal", "for_statement", "when_expression",
        "catch_block", "class_declaration",
    ],
    imports: &["import"],
    first: false,
    bare: true,
};

const C_STEPS: &[(&str, &str)] = &[
    ("pointer_declarator", "declarator"),
    ("array_declarator", "declarator"),
    ("function_declarator", "declarator"),
    ("init_declarator", "declarator"),
    ("parenthesized_declarator", ""),
    ("attributed_declarator", ""),
    ("reference_declarator", ""),
    ("structured_binding_declarator", ""),
    ("qualified_identifier", "name"),
];

static C: Table = Table {
    names: &["identifier", "type_identifier", "field_identifier"],
    steps: C_STEPS,
    makers: &[
        ("function_definition", "declarator", Function),
        ("declaration", "declarator", Value),
        ("field_declaration", "declarator", Field),
        ("struct_specifier", "name", Type),
        ("union_specifier", "name", Type),
        ("class_specifier", "name", Type),
        ("enum_specifier", "name", Type),
        ("type_definition", "declarator", Type),
        ("alias_declaration", "name", Type),
        ("concept_definition", "name", Type),
        ("namespace_definition", "name", Module),
        ("enumerator", "name", Case),
        ("preproc_def", "name", Macro),
        ("preproc_function_def", "name", Macro),
        ("parameter_declaration", "declarator", Local),
        ("optional_parameter_declaration", "declarator", Local),
        ("for_range_loop", "declarator", Local),
        ("type_parameter_declaration", "", Local),
    ],
    after: &[],
    holders: &["struct_specifier", "union_specifier", "class_specifier", "enum_specifier", "namespace_definition"],
    functions: &["function_definition", "lambda_expression"],
    scopes: &[
        "translation_unit", "compound_statement", "function_definition", "lambda_expression", "for_statement", "for_range_loop", "catch_clause", "if_statement",
        "while_statement", "template_declaration", "function_declarator", "preproc_function_def",
    ],
    imports: &["preproc_include"],
    first: false,
    bare: false,
};

static CPP: Table = Table { bare: true, names: &["identifier", "type_identifier", "field_identifier", "namespace_identifier"], ..C };

static RUBY: Table = Table {
    names: &["identifier", "constant", "instance_variable", "class_variable", "global_variable", "simple_symbol"],
    steps: &[("left_assignment_list", ""), ("destructured_parameter", ""), ("exception_variable", ""), ("scope_resolution", "name")],
    makers: &[
        ("method", "name", Function),
        ("singleton_method", "name", Function),
        ("alias", "name", Function),
        ("class", "name", Type),
        ("module", "name", Module),
        ("assignment", "left", Value),
        ("method_parameters", "", Local),
        ("block_parameters", "", Local),
        ("lambda_parameters", "", Local),
        ("optional_parameter", "name", Local),
        ("keyword_parameter", "name", Local),
        ("splat_parameter", "name", Local),
        ("hash_splat_parameter", "name", Local),
        ("block_parameter", "name", Local),
        ("rescue", "variable", Local),
        ("for", "pattern", Local),
    ],
    after: &[],
    holders: &["class", "module"],
    functions: &["method", "singleton_method"],
    scopes: &["program", "method", "singleton_method", "block", "do_block", "lambda", "class", "module"],
    imports: &[],
    first: true,
    bare: true,
};

static PHP: Table = Table {
    names: &["name"],
    steps: &[("variable_name", ""), ("list_literal", ""), ("pair", "")],
    makers: &[
        ("function_definition", "name", Function),
        ("method_declaration", "name", Function),
        ("class_declaration", "name", Type),
        ("interface_declaration", "name", Type),
        ("trait_declaration", "name", Type),
        ("enum_declaration", "name", Type),
        ("const_element", "", Value),
        ("enum_case", "name", Case),
        ("property_element", "name", Field),
        ("property_promotion_parameter", "name", Field),
        ("simple_parameter", "name", Local),
        ("variadic_parameter", "name", Local),
        ("assignment_expression", "left", Local),
        ("foreach_statement", "", Local),
        ("catch_clause", "name", Local),
        ("static_variable_declaration", "name", Local),
    ],
    after: &[],
    holders: &["class_declaration", "interface_declaration", "trait_declaration", "enum_declaration"],
    functions: &["function_definition", "method_declaration", "anonymous_function", "arrow_function"],
    scopes: &["program", "function_definition", "method_declaration", "anonymous_function", "arrow_function"],
    imports: &["namespace_use_declaration"],
    first: true,
    bare: false,
};

static C_SHARP: Table = Table {
    names: &["identifier", "implicit_parameter"],
    steps: &[("tuple_pattern", "name")],
    makers: &[
        ("class_declaration", "name", Type),
        ("struct_declaration", "name", Type),
        ("interface_declaration", "name", Type),
        ("enum_declaration", "name", Type),
        ("record_declaration", "name", Type),
        ("delegate_declaration", "name", Type),
        ("method_declaration", "name", Function),
        ("local_function_statement", "name", Function),
        ("property_declaration", "name", Field),
        ("enum_member_declaration", "name", Case),
        ("variable_declarator", "name", Value),
        ("variable_declarator", "", Value),
        ("parameter", "name", Local),
        ("parameter_list", "name", Local),
        ("lambda_expression", "parameters", Local),
        ("foreach_statement", "left", Local),
        ("catch_declaration", "name", Local),
        ("declaration_pattern", "name", Local),
        ("declaration_expression", "name", Local),
        ("type_parameter", "name", Local),
    ],
    after: &[],
    holders: &["class_declaration", "struct_declaration", "interface_declaration", "enum_declaration", "record_declaration"],
    functions: &[
        "method_declaration", "constructor_declaration", "local_function_statement", "lambda_expression", "anonymous_method_expression", "accessor_declaration",
        "operator_declaration", "indexer_declaration", "destructor_declaration",
    ],
    scopes: &[
        "compilation_unit", "block", "method_declaration", "constructor_declaration", "local_function_statement", "lambda_expression", "for_statement",
        "foreach_statement", "catch_clause", "using_statement", "operator_declaration", "indexer_declaration", "class_declaration", "struct_declaration",
        "interface_declaration", "record_declaration", "delegate_declaration",
    ],
    imports: &["using_directive"],
    first: false,
    bare: true,
};

static BASH: Table = Table {
    names: &["variable_name", "word"],
    makers: &[("function_definition", "name", Function), ("variable_assignment", "name", Value), ("for_statement", "variable", Value)],
    scopes: &["program"],
    first: true,
    ..NONE
};

static OTHER: Table = NONE;

impl Lang {
    /// What the code is coloured as.
    pub(crate) fn colours(self) -> &'static str {
        match self {
            Lang::Rust => "rs",
            Lang::Swift => "swift",
            Lang::TypeScript | Lang::Tsx => "ts",
            Lang::JavaScript => "js",
            Lang::Python => "py",
            Lang::Go => "go",
            Lang::Java => "java",
            Lang::Kotlin => "kt",
            Lang::C => "c",
            Lang::Cpp => "cpp",
            Lang::Ruby => "rb",
            Lang::Php => "php",
            Lang::CSharp => "cs",
            Lang::Bash => "sh",
            Lang::Other => "",
        }
    }

    /// By the file's name, or by the first line of a script without one.
    /// `None`: it isn't code.
    pub fn of(path: &str, first: &str) -> Option<Lang> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let Some((_, ext)) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) else {
            let has = |what: &str| first.contains(what);
            return match name {
                "Gemfile" | "Rakefile" | "Podfile" | "Fastfile" | "Brewfile" => Some(Lang::Ruby),
                _ if !first.starts_with("#!") => None,
                _ if has("python") => Some(Lang::Python),
                _ if has("node") || has("deno") || has("bun") => Some(Lang::JavaScript),
                _ if has("ruby") => Some(Lang::Ruby),
                _ if has("sh") => Some(Lang::Bash),
                _ => None,
            };
        };
        Some(match ext.to_ascii_lowercase().as_str() {
            "rs" => Lang::Rust,
            "swift" => Lang::Swift,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
            "py" | "pyi" => Lang::Python,
            "go" => Lang::Go,
            "java" => Lang::Java,
            "kt" | "kts" => Lang::Kotlin,
            "c" => Lang::C,
            // A header may be of either; what is C is C++ too, nearly.
            "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "ino" | "metal" | "cu" | "cuh" => Lang::Cpp,
            "rb" | "rake" | "gemspec" | "podspec" => Lang::Ruby,
            "php" => Lang::Php,
            "cs" => Lang::CSharp,
            "sh" | "bash" | "zsh" => Lang::Bash,
            "m" | "mm" | "dart" | "scala" | "groovy" | "gradle" | "lua" | "luau" | "sql" | "proto" | "graphql" | "gql" | "ex" | "exs" | "erl" | "hs" | "ml" | "mli" | "fs" | "clj" | "el"
            | "zig" | "nim" | "jl" | "r" | "pl" | "pm" | "vue" | "svelte" | "astro" | "tf" | "nix" | "ps1" | "psm1" | "vb" | "sol" | "glsl" | "wgsl" | "hlsl" | "bzl" | "star" | "wit" | "d" | "v" | "sv" | "vhd"
            | "fish" | "scss" | "less" => Lang::Other,
            _ => return None,
        })
    }

    /// Languages that call each other by name are one family.
    pub fn family(self) -> u8 {
        match self {
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => Lang::JavaScript as u8,
            Lang::C | Lang::Cpp => Lang::C as u8,
            Lang::Java | Lang::Kotlin => Lang::Java as u8,
            l => l as u8,
        }
    }

    pub(crate) fn table(self) -> &'static Table {
        match self {
            Lang::Rust => &RUST,
            Lang::Swift => &SWIFT,
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => &SCRIPT,
            Lang::Python => &PYTHON,
            Lang::Go => &GO,
            Lang::Java => &JAVA,
            Lang::Kotlin => &KOTLIN,
            Lang::C => &C,
            Lang::Cpp => &CPP,
            Lang::Ruby => &RUBY,
            Lang::Php => &PHP,
            Lang::CSharp => &C_SHARP,
            Lang::Bash => &BASH,
            Lang::Other => &OTHER,
        }
    }

    pub(crate) fn parser(self) -> Option<Language> {
        Some(match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Swift => tree_sitter_swift::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::Java => tree_sitter_java::LANGUAGE.into(),
            Lang::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
            Lang::C => tree_sitter_c::LANGUAGE.into(),
            Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Lang::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Lang::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Lang::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Lang::Bash => tree_sitter_bash::LANGUAGE.into(),
            Lang::Other => return None,
        })
    }
}
