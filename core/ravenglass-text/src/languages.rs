//! Which language a file is in, by its name or its first line.

/// The highlighter's name of the language, `None` for plain text.
pub(crate) fn language(path: &str, first: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let by_name = match name.as_str() {
        "makefile" | "gnumakefile" | "justfile" | "dockerfile" | "containerfile" | ".zshrc" | ".bashrc" | ".profile" | ".env" | "codeowners" | ".gitignore" | ".gitattributes" | ".dockerignore" => Some("sh"),
        "gemfile" | "rakefile" | "podfile" | "fastfile" | "brewfile" => Some("rb"),
        "cargo.lock" | "poetry.lock" | "uv.lock" | "pipfile" => Some("toml"),
        "build" | "workspace" | "build.bazel" => Some("py"),
        "license" | "copying" | "authors" | "changelog" | "readme" => return None,
        _ => None,
    };
    if by_name.is_some() {
        return by_name;
    }
    let Some((_, ext)) = name.rsplit_once('.') else {
        return first.starts_with("#!").then(|| if first.contains("python") { "py" } else if first.contains("node") { "js" } else if first.contains("ruby") { "rb" } else { "sh" });
    };
    Some(match ext {
        "rs" => "rs",
        "swift" | "swiftinterface" => "swift",
        "js" | "jsx" | "mjs" | "cjs" => "js",
        "ts" | "tsx" | "mts" | "cts" => "ts",
        "py" | "pyi" | "bzl" | "star" => "py",
        "go" => "go",
        "c" | "h" | "m" | "mm" | "metal" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "ino" => "cpp",
        "java" | "dart" | "scala" => "java",
        "kt" | "kts" | "gradle" | "groovy" => "kt",
        "rb" | "rake" | "gemspec" | "podspec" => "rb",
        "php" => "php",
        "cs" => "cs",
        "sh" | "bash" | "zsh" | "fish" | "ksh" | "env" | "mk" => "sh",
        "sql" => "sql",
        "lua" | "luau" => "lua",
        "proto" | "wit" => "proto",
        "nix" => "nix",
        "ps1" | "psm1" | "psd1" => "ps1",
        "scm" | "lisp" | "el" | "clj" | "cljs" | "edn" => "scm",
        "json" | "jsonc" | "json5" | "webmanifest" | "xcstrings" | "ipynb" | "resolved" => "json",
        "yaml" | "yml" => "yaml",
        "toml" | "ini" | "cfg" | "conf" | "editorconfig" | "properties" | "service" | "desktop" | "timer" => "toml",
        "html" | "htm" | "xml" | "svg" | "plist" | "vue" | "svelte" | "xhtml" | "storyboard" | "xib" | "entitlements" | "xaml" | "hbs" | "xcscheme" | "xcworkspacedata" | "csproj" | "astro" => "html",
        "css" => "css",
        "scss" | "sass" | "less" => "scss",
        "md" | "markdown" | "mdx" => "md",
        "diff" | "patch" => "diff",
        "txt" | "log" | "csv" | "tsv" | "rst" | "adoc" | "strings" | "lock" => return None,
        // Unknown code still has strings, numbers and comments.
        _ => "",
    })
}
