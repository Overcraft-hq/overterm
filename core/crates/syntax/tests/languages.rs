//! Which language a file is in, and that every one's queries compile.

use std::path::Path;

use overterm_syntax::Language;

fn of(name: &str, first_line: &str) -> Option<&'static str> {
    Language::of_file(&Path::new("/acme").join(name), first_line).map(|one| one.id)
}

/// A query written for another revision of its grammar names a node that
/// isn't there: its language would be plain, and nobody would be told.
#[test]
fn every_query_compiles() {
    for language in Language::all() {
        if let Err(error) = language.check_queries() {
            panic!("{}: {error}", language.id);
        }
    }
}

#[test]
fn by_the_files_name() {
    for name in [
        "main.tf",
        "prod.tfvars",
        "main.tofu",
        "acme.tftest.hcl",
        ".terraform.lock.hcl",
        "terragrunt.hcl",
        "root.hcl",
        "job.nomad",
    ] {
        assert_eq!(of(name, ""), Some("hcl"), "{name}");
    }
    for name in ["index.php", "view.phtml", "config.inc"] {
        assert_eq!(of(name, ""), Some("php"), "{name}");
    }
    for (name, id) in [
        ("main.tf.json", "json"),
        ("Dockerfile", "dockerfile"),
        ("Dockerfile.dev", "dockerfile"),
        ("web.Dockerfile", "dockerfile"),
        ("Makefile", "make"),
        ("x.tsx", "tsx"),
        ("X.PY", "python"),
        (".zshrc", "bash"),
        ("Cargo.lock", "toml"),
    ] {
        assert_eq!(of(name, ""), Some(id), "{name}");
    }
    assert_eq!(of("notes.xyz", ""), None);
    assert_eq!(of("LICENSE", "Apache License"), None);
}

#[test]
fn by_the_first_line_when_the_name_says_nothing() {
    for (line, id) in [
        ("#!/bin/sh", "bash"),
        ("#! /usr/bin/env zsh", "bash"),
        ("#!/usr/bin/env -S PYTHONPATH=. python3.12 -u", "python"),
        ("#!/usr/bin/env node", "javascript"),
        ("#!/usr/bin/env -S deno run", "typescript"),
        ("#!/usr/local/bin/ruby -w\r", "ruby"),
        ("<?xml version=\"1.0\"?>", "html"),
        ("<!DOCTYPE html>", "html"),
        ("<?php", "php"),
    ] {
        assert_eq!(of("script", line), Some(id), "{line}");
    }
    assert_eq!(of("script", "#!/usr/bin/env"), None);
    assert_eq!(of("script", "#!/opt/unknown"), None);
    // The name is asked first.
    assert_eq!(of("a.py", "#!/bin/sh"), Some("python"));
}

#[test]
fn by_what_a_fence_calls_it() {
    for (name, id) in [
        ("sh", "bash"),
        ("ts", "typescript"),
        (" Python ", "python"),
        ("markdown.inline", "markdown_inline"),
        ("terraform", "hcl"),
        ("jsx", "javascript"),
        ("C++", "cpp"),
        ("yml", "yaml"),
    ] {
        assert_eq!(Language::named(name).map(|one| one.id), Some(id), "{name}");
    }
    assert_eq!(Language::named(""), None);
    assert_eq!(Language::named("klingon"), None);
}
