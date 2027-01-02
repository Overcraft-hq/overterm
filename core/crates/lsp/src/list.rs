//! The servers there are for each language: which files are its, what makes a
//! folder its project, and where the program may be.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// How a server may be there, in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Candidate {
    /// A program of this name, run with these arguments.
    Program(&'static str, &'static [&'static str]),
    /// One that comes with Apple's developer tools; elsewhere a program like
    /// any other.
    Developer(&'static str),
    /// What Zed, if it is here, has downloaded for itself: gopls,
    /// terraform-ls, and scripts below its `languages`, which node runs.
    ZedGopls,
    ZedTerraform,
    ZedNode(&'static str, &'static [&'static str]),
}
use Candidate::{Developer, Program, ZedGopls, ZedNode, ZedTerraform};

#[derive(Debug)]
pub(crate) struct Spec {
    /// Its name here, in the settings too.
    pub(crate) id: &'static str,
    /// Endings of file names, in lower case, and the protocol's name for the
    /// language.
    endings: &'static [(&'static str, &'static str)],
    /// Whole file names. They come first: `tsconfig.json` is JSON with
    /// comments.
    names: &'static [(&'static str, &'static str)],
    /// The nearest folder above a file that has one of these is its project.
    markers: &'static [&'static str],
    pub(crate) candidates: &'static [Candidate],
    /// What its environment gets and loses is Terraform's
    /// ([`environment`](crate::environment)).
    pub(crate) is_terraform: bool,
}

const PLAIN: Spec =
    Spec { id: "", endings: &[], names: &[], markers: &[], candidates: &[], is_terraform: false };

const STDIO: &[&str] = &["--stdio"];

pub(crate) static SPECS: &[Spec] = &[
    Spec {
        id: "go",
        endings: &[("go", "go")],
        names: &[("go.mod", "go.mod")],
        markers: &["go.work", "go.mod"],
        candidates: &[Program("gopls", &[]), ZedGopls],
        ..PLAIN
    },
    Spec {
        id: "typescript",
        endings: &[
            ("ts", "typescript"),
            ("mts", "typescript"),
            ("cts", "typescript"),
            ("tsx", "typescriptreact"),
            ("js", "javascript"),
            ("mjs", "javascript"),
            ("cjs", "javascript"),
            ("jsx", "javascriptreact"),
        ],
        markers: &["tsconfig.json", "jsconfig.json", "package.json"],
        candidates: &[
            Program("typescript-language-server", STDIO),
            Program("vtsls", STDIO),
            ZedNode("vtsls/node_modules/@vtsls/language-server/bin/vtsls.js", STDIO),
        ],
        ..PLAIN
    },
    Spec {
        id: "python",
        endings: &[("py", "python"), ("pyi", "python")],
        markers: &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "pyrightconfig.json",
            "requirements.txt",
        ],
        candidates: &[
            Program("basedpyright-langserver", STDIO),
            Program("pyright-langserver", STDIO),
            ZedNode("basedpyright/node_modules/basedpyright/langserver.index.js", STDIO),
        ],
        ..PLAIN
    },
    Spec {
        id: "rust",
        endings: &[("rs", "rust")],
        markers: &["Cargo.toml"],
        candidates: &[Program("rust-analyzer", &[])],
        ..PLAIN
    },
    Spec {
        id: "swift",
        endings: &[("swift", "swift")],
        markers: &["Package.swift", "buildServer.json", "compile_commands.json"],
        candidates: &[Developer("sourcekit-lsp")],
        ..PLAIN
    },
    Spec {
        id: "c",
        endings: &[
            ("c", "c"),
            ("h", "c"),
            ("cc", "cpp"),
            ("cpp", "cpp"),
            ("cxx", "cpp"),
            ("c++", "cpp"),
            ("hh", "cpp"),
            ("hpp", "cpp"),
            ("hxx", "cpp"),
            ("m", "objective-c"),
            ("mm", "objective-cpp"),
        ],
        markers: &["compile_commands.json", "compile_flags.txt", ".clangd"],
        candidates: &[Program("clangd", &[]), Developer("clangd")],
        ..PLAIN
    },
    Spec {
        id: "json",
        endings: &[("json", "json"), ("jsonc", "jsonc")],
        names: &[
            ("tsconfig.json", "jsonc"),
            ("jsconfig.json", "jsonc"),
            (".eslintrc.json", "jsonc"),
        ],
        candidates: &[
            Program("vscode-json-language-server", STDIO),
            ZedNode(
                "json-language-server/node_modules/vscode-langservers-extracted/bin/\
                 vscode-json-language-server",
                STDIO,
            ),
        ],
        ..PLAIN
    },
    Spec {
        id: "yaml",
        endings: &[("yaml", "yaml"), ("yml", "yaml")],
        candidates: &[
            Program("yaml-language-server", STDIO),
            ZedNode(
                "yaml-language-server/node_modules/yaml-language-server/bin/yaml-language-server",
                STDIO,
            ),
        ],
        ..PLAIN
    },
    Spec {
        id: "bash",
        endings: &[("sh", "shellscript"), ("bash", "shellscript"), ("zsh", "shellscript")],
        names: &[
            (".bashrc", "shellscript"),
            (".bash_profile", "shellscript"),
            (".zshrc", "shellscript"),
            (".zprofile", "shellscript"),
            (".profile", "shellscript"),
        ],
        candidates: &[
            Program("bash-language-server", &["start"]),
            ZedNode(
                "bash-language-server/node_modules/bash-language-server/out/cli.js",
                &["start"],
            ),
        ],
        ..PLAIN
    },
    Spec {
        id: "php",
        endings: &[
            ("php", "php"),
            ("phtml", "php"),
            ("php4", "php"),
            ("php5", "php"),
            ("phps", "php"),
            ("inc", "php"),
            ("ctp", "php"),
        ],
        markers: &["composer.json"],
        candidates: &[Program("intelephense", STDIO), Program("phpactor", &["language-server"])],
        ..PLAIN
    },
    // No markers: a checkout has one server, whichever of its roots is open.
    Spec {
        id: "terraform",
        endings: &[("tf", "terraform"), ("tfvars", "terraform-vars"), ("tofu", "opentofu")],
        candidates: &[Program("terraform-ls", &["serve"]), ZedTerraform],
        is_terraform: true,
        ..PLAIN
    },
];

/// The servers of this file's language, and its name in the protocol.
pub(crate) fn spec(path: &Path) -> Option<(&'static Spec, &'static str)> {
    let name = path.file_name()?.to_str()?;
    let by_name = |spec: &'static Spec| named(spec.names, name).map(|language| (spec, language));
    if let Some(found) = SPECS.iter().find_map(by_name) {
        return Some(found);
    }
    let ending = path.extension()?.to_str()?.to_lowercase();
    SPECS.iter().find_map(|spec| Some((spec, named(spec.endings, &ending)?)))
}

fn named(list: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    list.iter().find(|(known, _)| *known == name).map(|&(_, language)| language)
}

impl Spec {
    /// The folder of the project a file is in: the nearest with one of the
    /// markers, else the checkout's top, else its own.
    pub(crate) fn root(&self, file: &Path) -> Option<PathBuf> {
        let folder = file.parent()?;
        nearest(folder, self.markers)
            .or_else(|| checkout(folder))
            .or_else(|| Some(folder.to_owned()))
    }

    /// The programs that may be it, by the names a person installs them under.
    pub(crate) fn programs(&self) -> Vec<&'static str> {
        let name = |candidate: &Candidate| match candidate {
            Program(name, _) | Developer(name) => Some(*name),
            ZedGopls | ZedTerraform | ZedNode(..) => None,
        };
        self.candidates.iter().filter_map(name).collect()
    }

    /// What it is told at its start. Overterm runs `terraform validate`
    /// itself, without credentials; `terraform` is the one it uses, where
    /// known: the server would look for one of its own.
    pub(crate) fn options(&self, terraform: Option<&Path>) -> Option<Value> {
        if !self.is_terraform {
            return None;
        }
        let mut options = json!({
            "indexing": {"ignoreDirectoryNames": [".terragrunt-cache", "node_modules"]},
            "experimentalFeatures": {"validateOnSave": false},
        });
        if let Some(terraform) = terraform.and_then(Path::to_str) {
            options["terraform"] = json!({"path": terraform});
        }
        Some(options)
    }
}

/// The top of the checkout `folder` is in; a linked worktree's `.git` is a
/// file.
pub(crate) fn checkout(folder: &Path) -> Option<PathBuf> {
    nearest(folder, &[".git"])
}

fn nearest(folder: &Path, names: &[&str]) -> Option<PathBuf> {
    let has_one = |folder: &&Path| names.iter().any(|name| folder.join(name).exists());
    folder.ancestors().take(256).find(has_one).map(Path::to_owned)
}

/// What a person calls the server: `gopls_0.23.0_go_1.27.0` is gopls, and
/// node is the script it runs.
pub(crate) fn server_name(program: &Path, arguments: &[String]) -> String {
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut full = name(program);
    if matches!(full.as_str(), "node" | "node.exe")
        && let Some(script) = arguments.iter().find(|argument| !argument.starts_with('-'))
    {
        full = name(Path::new(script));
    }
    let endings = [".exe", ".cmd", ".js", ".mjs", ".cjs"];
    let short = endings.iter().find_map(|ending| full.strip_suffix(ending)).unwrap_or(&full);
    let is_version = |at: usize| {
        let version = &short[at + 1..];
        version
            .strip_prefix('v')
            .unwrap_or(version)
            .starts_with(|first: char| first.is_ascii_digit())
    };
    let end = short.match_indices(['_', '-']).map(|(at, _)| at).find(|&at| is_version(at));
    match &short[..end.unwrap_or(short.len())] {
        "" => full.clone(),
        short => short.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn each_file_has_its_language() {
        let of = |name: &str| spec(&Path::new("/acme").join(name)).map(|(spec, id)| (spec.id, id));
        for (name, server, language) in [
            ("main.go", "go", "go"),
            ("go.mod", "go", "go.mod"),
            ("a.ts", "typescript", "typescript"),
            ("a.tsx", "typescript", "typescriptreact"),
            ("a.mjs", "typescript", "javascript"),
            ("a.jsx", "typescript", "javascriptreact"),
            ("a.py", "python", "python"),
            ("lib.rs", "rust", "rust"),
            ("App.swift", "swift", "swift"),
            ("x.c", "c", "c"),
            ("x.h", "c", "c"),
            ("x.cpp", "c", "cpp"),
            ("x.m", "c", "objective-c"),
            ("package.json", "json", "json"),
            ("tsconfig.json", "json", "jsonc"),
            ("a.JSONC", "json", "jsonc"),
            ("ci.yml", "yaml", "yaml"),
            ("build.sh", "bash", "shellscript"),
            (".zshrc", "bash", "shellscript"),
            ("index.php", "php", "php"),
            ("main.tf", "terraform", "terraform"),
            ("prod.tfvars", "terraform", "terraform-vars"),
            ("main.tofu", "terraform", "opentofu"),
            ("main.tf.json", "json", "json"),
        ] {
            assert_eq!(of(name), Some((server, language)), "{name}");
        }
        for none in ["README.md", "Makefile", ".terraform.lock.hcl", "terragrunt.hcl", "go", ""] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    #[test]
    fn a_person_can_be_told_what_to_install() {
        for (name, first) in
            [("a.go", "gopls"), ("a.rs", "rust-analyzer"), ("a.py", "basedpyright-langserver")]
        {
            assert_eq!(spec(Path::new(name)).unwrap().0.programs().first(), Some(&first), "{name}");
        }
        assert!(SPECS.iter().all(|spec| !spec.programs().is_empty()));
    }

    #[test]
    fn the_root_is_the_markers_the_checkouts_or_the_folder() {
        let base = tempfile::tempdir().unwrap();
        let repo = base.path().join("repo");
        for folder in [".git", "svc/pkg", "web"] {
            fs::create_dir_all(repo.join(folder)).unwrap();
        }
        fs::create_dir_all(base.path().join("loose")).unwrap();
        fs::write(repo.join("svc/go.mod"), "").unwrap();
        let root = |file: &Path| spec(file).unwrap().0.root(file).unwrap();
        assert_eq!(root(&repo.join("svc/pkg/a.go")), repo.join("svc"));
        assert_eq!(root(&repo.join("web/x.go")), repo);
        assert_eq!(root(&repo.join("svc/pkg/main.tf")), repo);
        assert_eq!(checkout(&repo.join("svc")), Some(repo));
        let loose = base.path().join("loose");
        if checkout(&loose).is_none() {
            assert_eq!(root(&loose.join("a.sh")), loose);
        }
    }

    #[test]
    fn only_terraform_is_told_something_at_its_start() {
        let terraform = Path::new("/opt/acme/bin/terraform");
        for spec in SPECS {
            assert_eq!(spec.options(Some(terraform)).is_some(), spec.id == "terraform");
        }
        let spec = SPECS.iter().find(|spec| spec.id == "terraform").unwrap();
        assert!(spec.markers.is_empty());
        let options = spec.options(Some(terraform)).unwrap();
        assert_eq!(options["experimentalFeatures"]["validateOnSave"], false);
        assert_eq!(options["terraform"]["path"], "/opt/acme/bin/terraform");
        assert_eq!(options["indexing"]["ignoreDirectoryNames"][0], ".terragrunt-cache");
        assert!(spec.options(None).unwrap()["terraform"].is_null());
    }

    #[test]
    fn a_servers_name_has_no_version() {
        let name = |program: &str, arguments: &[&str]| {
            let arguments: Vec<_> = arguments.iter().map(|one| (*one).to_owned()).collect();
            server_name(Path::new(program), &arguments)
        };
        assert_eq!(name("/zed/gopls_0.23.0_go_1.27.0", &[]), "gopls");
        assert_eq!(name("/x/node", &["/zed/bin/vtsls.js", "--stdio"]), "vtsls");
        assert_eq!(name("/x/node", &["--no-warnings", "/zed/bin/vtsls.js"]), "vtsls");
        assert_eq!(name("/x/rust-analyzer", &[]), "rust-analyzer");
        assert_eq!(name("/x/terraform-ls-v0.36.4", &["serve"]), "terraform-ls");
        assert_eq!(name("/x/basedpyright-langserver", &[]), "basedpyright-langserver");
        assert_eq!(name("/x/clangd.exe", &[]), "clangd");
        assert_eq!(name("/x/_1", &[]), "_1");
    }
}
