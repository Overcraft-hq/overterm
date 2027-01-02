//! The languages, and how a file's is told.

use std::fmt;
use std::path::Path;
use std::sync::LazyLock;

use overterm_text::commands::CommentStyle;
use tree_sitter::{Query, QueryError};

use crate::grammar::Grammar;
use crate::symbols::only_definitions;

/// A language the editor colours.
pub struct Language {
    /// As the grammars, the queries and `overterm-text`'s commands name it:
    /// "typescript", "markdown_inline".
    pub id: &'static str,
    /// As a person would say it.
    pub name: &'static str,
    /// In lower case, without the dot.
    pub extensions: &'static [&'static str],
    /// Files known by their whole name.
    pub file_names: &'static [&'static str],
    /// What a Markdown fence or a query may call it, in lower case.
    pub aliases: &'static [&'static str],
    /// Programs a first line of `#!` names.
    pub interpreters: &'static [&'static str],
    /// How a comment is written, where it has any.
    pub comment: Option<CommentStyle>,
    pub(crate) compiled: LazyLock<Compiled, fn() -> Compiled>,
}

/// A language's grammar with its queries, read the first time it is needed.
pub(crate) struct Compiled {
    pub grammar: tree_sitter::Language,
    pub highlights: Option<Query>,
    pub injections: Option<Query>,
    /// What is defined in a text, and by which name.
    pub tags: Option<Query>,
}

impl fmt::Debug for Language {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Language({})", self.id)
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Language {}

impl Language {
    pub fn all() -> &'static [Self] {
        &LANGUAGES
    }

    /// A file's language: by its name, else its extension, else its first
    /// line (`#!/bin/sh`, `<?xml …`). None: it is shown plain.
    pub fn of_file(path: &Path, first_line: &str) -> Option<&'static Self> {
        let name = path.file_name()?.to_string_lossy();
        if let Some(found) = LANGUAGES.iter().find(|one| one.file_names.contains(&&*name)) {
            return Some(found);
        }
        if name.starts_with("Dockerfile.") || name.ends_with(".Dockerfile") {
            return Self::named("dockerfile");
        }
        let extension = path.extension().map(|one| one.to_string_lossy().to_lowercase());
        let known = extension.and_then(|extension| {
            LANGUAGES.iter().find(|one| one.extensions.contains(&&*extension))
        });
        known.or_else(|| Self::of_first_line(first_line))
    }

    fn of_first_line(line: &str) -> Option<&'static Self> {
        if let Some(command) = line.strip_prefix("#!") {
            // `#!/usr/bin/env -S NAME=x python3 -u`: the first word that names
            // a program, by its last part and without its version.
            let program = command
                .split_whitespace()
                .filter(|word| !word.starts_with('-') && !word.contains('='))
                .map(|word| word.rsplit(['/', '\\']).next().unwrap_or(word))
                .find(|word| *word != "env")?;
            let program =
                program.trim_end_matches(|char: char| char.is_ascii_digit() || char == '.');
            return LANGUAGES.iter().find(|one| one.interpreters.contains(&program));
        }
        let start = line.trim_start().to_lowercase();
        if start.starts_with("<?php") {
            Self::named("php")
        } else if ["<?xml", "<!doctype html", "<html"].iter().any(|one| start.starts_with(one)) {
            Self::named("html")
        } else {
            None
        }
    }

    /// What a fence or a query calls "ts", "Python" or "markdown.inline".
    pub fn named(name: &str) -> Option<&'static Self> {
        let name = name.trim().to_lowercase();
        let by_alias = LANGUAGES.iter().find(|one| one.id == name || one.aliases.contains(&&*name));
        by_alias.or_else(|| LANGUAGES.iter().find(|one| one.extensions.contains(&&*name)))
    }

    /// Whether it is known what defines a name in it ([`Tree::symbols`]).
    ///
    /// [`Tree::symbols`]: crate::Tree::symbols
    pub fn has_symbols(&self) -> bool {
        self.compiled.tags.is_some()
    }

    /// Its queries, compiled: what a test asks of every language. In the app
    /// one that doesn't compile leaves its language plain.
    pub fn check_queries(&self) -> Result<(), QueryError> {
        let grammar = Grammar::named(self.id);
        for query in [grammar.highlights, grammar.injections, grammar.tags] {
            Query::new(&grammar.language(), query)?;
        }
        Ok(())
    }
}

fn compile(id: &str) -> Compiled {
    let source = Grammar::named(id);
    let grammar = source.language();
    let query =
        |text: &str| (!text.is_empty()).then(|| Query::new(&grammar, text)).and_then(Result::ok);
    let (highlights, injections) = (query(source.highlights), query(source.injections));
    let tags = query(source.tags).map(only_definitions);
    Compiled { grammar, highlights, injections, tags }
}

const SLASHES: Option<CommentStyle> = Some(CommentStyle::Line("//"));
const HASH: Option<CommentStyle> = Some(CommentStyle::Line("#"));
const DASHES: Option<CommentStyle> = Some(CommentStyle::Line("--"));
const MARKUP: Option<CommentStyle> = Some(CommentStyle::Block("<!--", "-->"));

macro_rules! languages {
    ($($id:literal $name:literal $comment:expr, [$($extension:literal)*], [$($file:literal)*],
        [$($alias:literal)*], [$($program:literal)*];)*) => {
        static LANGUAGES: [Language; [$($id),*].len()] = [$(Language {
            id: $id,
            name: $name,
            extensions: &[$($extension),*],
            file_names: &[$($file),*],
            aliases: &[$($alias),*],
            interpreters: &[$($program),*],
            comment: $comment,
            compiled: LazyLock::new(|| compile($id)),
        }),*];
    };
}

// id, name, comment, [extensions], [file names], [aliases], [interpreters]
languages! {
    "swift" "Swift" SLASHES, ["swift"], [], [], ["swift"];
    "go" "Go" SLASHES, ["go"], [], ["golang"], [];
    "typescript" "TypeScript" SLASHES, ["ts" "mts" "cts"], [], [], ["deno" "ts-node" "tsx"];
    "tsx" "TSX" SLASHES, ["tsx"], [], ["typescriptreact"], [];
    "javascript" "JavaScript" SLASHES, ["js" "jsx" "mjs" "cjs"], [], ["node" "javascriptreact"],
        ["node" "nodejs" "bun"];
    "rust" "Rust" SLASHES, ["rs"], [], [], [];
    "python" "Python" HASH, ["py" "pyi" "pyw"], [], ["python3"], ["python" "pypy"];
    "json" "JSON" SLASHES, ["json" "jsonc" "json5" "jsonl"],
        [".prettierrc" ".babelrc" ".eslintrc"], [], [];
    "bash" "Shell" HASH, ["sh" "bash" "zsh" "ksh" "env" "envrc"],
        [".zshrc" ".bashrc" ".bash_profile" ".zprofile" ".profile" ".env" ".envrc"],
        ["shell" "shellscript" "console"], ["sh" "bash" "zsh" "ksh" "dash" "ash"];
    "c" "C" SLASHES, ["c" "h"], [], [], [];
    "cpp" "C++" SLASHES, ["cc" "cpp" "cxx" "hpp" "hh" "hxx" "m" "mm"], [],
        ["c++" "objc" "objective-c"], [];
    "markdown" "Markdown" MARKUP, ["md" "markdown" "mdx" "mdc"], [], [], [];
    "markdown_inline" "Markdown" None, [], [], ["markdown.inline" "markdown-inline"], [];
    "yaml" "YAML" HASH, ["yaml" "yml"], [".clang-format" ".yamllint"], [], [];
    "toml" "TOML" HASH, ["toml"], ["Cargo.lock" "uv.lock" "poetry.lock"], [], [];
    "zig" "Zig" SLASHES, ["zig" "zon"], [], [], [];
    "sql" "SQL" DASHES, ["sql"], [], ["postgres" "postgresql" "mysql" "sqlite"], [];
    "html" "HTML" MARKUP, ["html" "htm" "xhtml" "svg" "xml" "plist"], [], [], [];
    "css" "CSS" Some(CommentStyle::Block("/*", "*/")), ["css" "scss" "less"], [], [], [];
    "dockerfile" "Dockerfile" HASH, ["dockerfile"], ["Dockerfile" "Containerfile"],
        ["docker"], [];
    "make" "Makefile" HASH, ["mk" "mak"],
        ["Makefile" "makefile" "GNUmakefile" "Justfile" "justfile"], ["makefile"], ["make" "gmake"];
    "lua" "Lua" DASHES, ["lua"], [], [], ["lua" "luajit"];
    "ruby" "Ruby" HASH, ["rb" "rake" "gemspec"], ["Gemfile" "Rakefile" "Brewfile" "Podfile"],
        [], ["ruby"];
    "java" "Java" SLASHES, ["java"], [], [], [];
    "kotlin" "Kotlin" SLASHES, ["kt" "kts"], [], [], ["kotlin"];
    "diff" "Diff" None, ["diff" "patch"], [], [], [];
    // Terraform, OpenTofu, Terragrunt, Nomad: HCL. `x.tftest.hcl` is by its
    // last extension; `x.tf.json` stays JSON.
    "hcl" "Terraform" HASH, ["tf" "tfvars" "hcl" "tofu" "nomad"],
        [".terraform.lock.hcl" "terragrunt.hcl" "root.hcl"], ["terraform" "opentofu"], [];
    // With the HTML around it, which its queries give to the HTML grammar.
    "php" "PHP" SLASHES, ["php" "phtml" "php4" "php5" "phps" "inc" "ctp"], [], [], ["php"];
}
