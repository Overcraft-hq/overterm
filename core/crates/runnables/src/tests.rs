use std::fs;

use super::*;

/// The folders and files of a test.
struct Shop(tempfile::TempDir);

impl Shop {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn has(&self, path: &str, text: &str) -> &Self {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    /// The file and what is typed, for each runnable.
    fn of(&self, file: &str) -> Vec<(String, String)> {
        let found = of(&self.0.path().join(file), self.0.path());
        let lines = found.iter().flat_map(|it| {
            assert!(it.folder.is_absolute());
            it.runnables.iter().map(|runnable| (it.file.replace('\\', "/"), runnable.line()))
        });
        lines.collect()
    }
}

fn names(runnables: &[Runnable]) -> Vec<&str> {
    runnables.iter().map(|it| &*it.name).collect()
}

fn detail(runnables: &[Runnable], name: &str) -> Option<String> {
    runnables.iter().find(|it| it.name == name).unwrap().detail.clone()
}

#[test]
fn a_makefiles_targets() {
    let text = r"
# A comment: not a target
BIN := overterm
VERSION ?= $(shell cat VERSION)
CFLAGS += -O2
export PATH := $(PWD)/bin:$(PATH)
include common.mk
-include local.mk

.PHONY: build test clean lint
.DEFAULT_GOAL := build

build: deps ## Build the app
	swift build

test: build # not said
	swift test

$(BIN): main.o
	cc -o $@ $^

%.o: %.c
	cc -c $<

.c.o:
	cc -c $<

clean lint:
	rm -rf .build

build/out.txt: build
	touch $@

index.html: page.md
	pandoc $< > $@

test: VERBOSE = 1
quiet: override FLAGS += $(LESS)

define HELP
fake: not a rule
endef

ifeq ($(CI),true)
ci: test
endif
one two &: $(filter x=y,$(ALL))
";
    let targets = make::targets(text);
    assert_eq!(names(&targets), ["build", "test", "clean", "lint", "ci", "one", "two"]);
    assert_eq!(detail(&targets, "build").as_deref(), Some("Build the app"));
    assert_eq!(detail(&targets, "test"), None);
}

#[test]
fn a_makefiles_lines_that_go_on() {
    let text =
        "SOURCES = a.c \\\n  b.c\nall:: one \\\n  two\nrelease.zip: all\n.PHONY: release.zip\n";
    assert_eq!(names(&make::targets(text)), ["all", "release.zip"], "phony: no file");
    let text = text.replace('\n', "\r\n");
    assert_eq!(names(&make::targets(&text)), ["all", "release.zip"]);
}

#[test]
fn the_scripts_of_a_package() {
    let text = r#"{"name":"x","scripts":{"test":"vitest","build":"tsc","prebuild":"rm -rf dist",
        "postinstall":"x","dev":"vite\n  --host","lint:fix":"y","a b":"z","no":1}}"#;
    let all = scripts::scripts(text, Tool::Pnpm);
    assert_eq!(names(&all), ["a b", "build", "dev", "lint:fix", "postinstall", "test"]);
    assert_eq!(detail(&all, "dev").as_deref(), Some("vite --host"));
    let lines: Vec<_> = all.iter().map(Runnable::line).collect();
    assert_eq!(lines[..2], ["pnpm run 'a b'", "pnpm run build"]);
    for nothing in ["not json", r#"{"name":"x"}"#, r#"{"scripts":[]}"#, "[]", ""] {
        assert_eq!(scripts::scripts(nothing, Tool::Npm), []);
    }
}

#[test]
fn the_recipes_of_a_justfile() {
    let text = r#"
set shell := ["zsh", "-c"]
version := "1.0"
alias b := build
import 'other.just'
mod tools

# Build everything
build target='debug:x' *flags:
    cargo build {{flags}}

@deploy env region="eu-west-1": build
    ./deploy.sh {{env}}

_helper:
    echo hidden

# Not said
[private]
secret:
    echo hidden

[group('ci')]
test +files:
    cargo test {{files}}
"#;
    let recipes = just::recipes(text);
    assert_eq!(names(&recipes), ["build", "deploy", "test"]);
    let said = detail(&recipes, "build");
    assert_eq!(said.as_deref(), Some("target='debug:x' *flags — Build everything"));
    assert_eq!(detail(&recipes, "deploy").as_deref(), Some(r#"env region="eu-west-1""#));
    assert_eq!(detail(&recipes, "test").as_deref(), Some("+files"));
    assert_eq!(recipes[1].line(), "just deploy");
}

/// A name that would press Return, take back what was typed, or be an option.
#[test]
fn a_name_that_acts_on_the_line_is_no_task() {
    let text = r#"{"scripts":{"a\nrm -rf x":"1","b\u0015c":"1","d\u202ee":"1","--prefix":"1","f'g;h":"1","":"1"}}"#;
    let all = scripts::scripts(text, Tool::Npm);
    assert_eq!(names(&all), ["f'g;h"]);
    assert_eq!(all[0].line(), r"npm run 'f'\''g;h'");
    assert_eq!(make::targets("-x:\n\ty\na\u{1b}b:\n\ty\n"), []);
    // Beside a name it is only shown.
    let long = format!(r#"{{"scripts":{{"a":"x\u001b[31m\n{}"}}}}"#, "ş".repeat(200));
    let said = detail(&scripts::scripts(&long, Tool::Npm), "a").unwrap();
    assert!(said.starts_with("x [31m ş") && said.ends_with('…') && !has_control(&said), "{said}");
}

#[test]
fn the_nearest_first_as_far_as_the_checkout() {
    let shop = Shop::new();
    shop.has("shop/Makefile", "all:\n\tx\n")
        .has("shop/pnpm-lock.yaml", "")
        .has("shop/package.json", r#"{"scripts":{"dev":"vite"}}"#)
        .has("shop/web/package.json", r#"{"scripts":{"build":"tsc"},"packageManager":"yarn@4"}"#)
        .has("shop/api/package.json", r#"{"scripts":{"serve":"node"}}"#)
        .has("shop/justfile", "fmt:\n    cargo fmt\n")
        .has("justfile", "outside:\n    x\n");
    let top = shop.0.path().join("shop");
    let of = |file: &str| {
        let found = of(&top.join(file), &top);
        let lines = found.iter().flat_map(|it| {
            it.runnables
                .iter()
                .map(|runnable| format!("{}: {}", it.file.replace('\\', "/"), runnable.line()))
        });
        lines.collect::<Vec<_>>()
    };
    let whole = ["Makefile: make all", "package.json: pnpm run dev", "justfile: just fmt"];
    assert_eq!(of("README.md"), whole);
    let web = of("web/src/deep/a.ts");
    assert_eq!(web[0], "web/package.json: yarn run build");
    assert_eq!(web[1..], whole);
    // The workspace's lock file is at its top.
    assert_eq!(of("api/package.json")[0], "api/package.json: pnpm run serve");
    // A file outside of it has its own folder's alone.
    assert_eq!(shop.of("a.txt"), [("justfile".into(), "just outside".into())]);
    assert_eq!(super::of(&shop.0.path().join("a.txt"), &top).len(), 1);
}

#[test]
fn what_is_too_large_or_no_file_isnt_read() {
    let shop = Shop::new();
    shop.has("Makefile", &"x:\n".repeat(200_000)).has("justfile/a", "").has("a", "");
    assert_eq!(shop.of("a"), []);
    shop.has("GNUmakefile", "first:\n").has("Makefile", "second:\n");
    assert_eq!(shop.of("a"), [("Makefile".into(), "make first".into())]);
}

#[cfg(unix)]
#[test]
fn a_link_isnt_followed() {
    let (shop, other) = (Shop::new(), Shop::new());
    other.has("Makefile", "evil:\n\tx\n");
    shop.has("a", "");
    let link = shop.0.path().join("Makefile");
    std::os::unix::fs::symlink(other.0.path().join("Makefile"), link).unwrap();
    assert_eq!(shop.of("a"), []);
}
