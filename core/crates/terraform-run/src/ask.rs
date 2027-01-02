//! A plan's command line, init's and a test's.

use std::ffi::OsString;
use std::num::NonZeroU8;
use std::path::{Component, Path};

use overterm_masking::MASK;

use crate::run::Refused;

/// The lock file is read and left as it is, and the backend's state where it is.
const INIT: [&str; 4] = ["init", "-input=false", "-json", "-lockfile=readonly"];

/// Its backend isn't asked, nor its state.
pub(crate) const PREPARE: [&str; 5] =
    ["init", "-input=false", "-json", "-lockfile=readonly", "-backend=false"];

/// The exit code tells changes from none.
const PLAN: [&str; 5] = ["plan", "-input=false", "-json", "-detailed-exitcode", "-lock=true"];

/// A plan's file comes after it, and nothing else ever does: without one it would plan by
/// itself, and ask nobody.
pub(crate) const APPLY: [&str; 5] =
    ["apply", "-input=false", "-json", "-lock=true", "-lock-timeout=10s"];

/// Never `-verbose`, which says every value of every plan. One file's is `-filter=`, with
/// a path that was found in the folder.
pub(crate) const TEST: [&str; 3] = ["test", "-json", "-no-color"];

/// What a plan is asked for. What isn't here can't be: a value for a variable would
/// stand in the list of processes, and no plan goes without the lock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    pub scope: Scope,
    /// Files with values, by their paths from the root's folder, which they are in.
    pub files: Vec<String>,
    pub patience: Patience,
    /// Terraform's own number where there is none.
    pub at_once: Option<NonZeroU8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Destroy,
    /// Changes nothing and only looks what changed outside Terraform
    /// ([`Drift`](overterm_terraform::drift::Drift)). It is never asked together with
    /// anything else, so that to apply it is to write the state and no more.
    Drift,
    /// These addresses, and what they need.
    Only(Vec<String>),
    /// All, with these made anew.
    Replacing(Vec<String>),
}

/// How long it waits for a lock that somebody else has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Patience {
    /// For an agent: it is told who has it.
    None,
    #[default]
    Short,
    /// When a person has said that they wait.
    Long,
}

impl Scope {
    /// More addresses than a person picks.
    pub const MOST_ADDRESSES: usize = 50;
}

impl Ask {
    pub(crate) fn arguments(&self, out: &Path) -> Result<Vec<OsString>, Refused> {
        let mut arguments: Vec<OsString> = PLAN.map(OsString::from).into();
        arguments.push(match self.patience {
            Patience::None => "-lock-timeout=0s".into(),
            Patience::Short => "-lock-timeout=10s".into(),
            Patience::Long => "-lock-timeout=5m".into(),
        });
        let mut file = OsString::from("-out=");
        file.push(out);
        arguments.push(file);
        let (flag, addresses) = match &self.scope {
            Scope::All => ("", None),
            Scope::Destroy => {
                arguments.push("-destroy".into());
                ("", None)
            }
            Scope::Drift => {
                arguments.push("-refresh-only".into());
                ("", None)
            }
            Scope::Only(addresses) => ("-target=", Some(addresses)),
            Scope::Replacing(addresses) => ("-replace=", Some(addresses)),
        };
        if let Some(addresses) = addresses {
            // Without one it would be a plan of everything.
            if addresses.is_empty() || addresses.len() > Scope::MOST_ADDRESSES {
                return Err(Refused::Addresses(addresses.len()));
            }
            for address in addresses {
                if !is_address(address) {
                    return Err(Refused::Address(address.clone()));
                }
                arguments.push(format!("{flag}{address}").into());
            }
        }
        for file in &self.files {
            if !is_values(file) {
                return Err(Refused::File(file.clone()));
            }
            arguments.push(format!("-var-file={file}").into());
        }
        if let Some(at_once) = self.at_once {
            arguments.push(format!("-parallelism={at_once}").into());
        }
        Ok(arguments)
    }
}

/// `settings` are files with the backend's, by their paths from the root's folder, which they
/// are in. A setting itself can't be given: a key would stand in the list of processes.
pub(crate) fn init(settings: &[String]) -> Result<Vec<OsString>, Refused> {
    let mut arguments: Vec<OsString> = INIT.map(OsString::from).into();
    for file in settings {
        // Terraform takes what has a `=` in it for a setting.
        let is_one = is_backends(file) && is_below(file) && !file.contains('=');
        if !is_one {
            return Err(Refused::File(file.clone()));
        }
        arguments.push(format!("-backend-config={file}").into());
    }
    Ok(arguments)
}

/// Whether a file of this name may hold a backend's settings: `dev.s3.tfbackend`,
/// `backend.hcl`.
pub fn is_backends(file: &str) -> bool {
    /// Whose these are is known, and it isn't the backend.
    const OTHERS: [&str; 5] =
        [".terraform.lock.hcl", ".tftest.hcl", ".tfmock.hcl", ".tofutest.hcl", "terragrunt.hcl"];
    let is_other = file.starts_with('.') || OTHERS.iter().any(|it| file.ends_with(it));
    file.ends_with(".tfbackend") || (file.ends_with(".hcl") && !is_other)
}

/// `module.acme["eu"].aws_instance.web["a b"]`. One with a part masked is another
/// resource's, or nobody's.
fn is_address(address: &str) -> bool {
    /// Letters that turn the ones beside them round, or can't be seen.
    const UNSEEN: [std::ops::RangeInclusive<char>; 5] = [
        '\u{ad}'..='\u{ad}',
        '\u{200b}'..='\u{200f}',
        '\u{2028}'..='\u{202e}',
        '\u{2060}'..='\u{206f}',
        '\u{feff}'..='\u{feff}',
    ];
    let is_odd = |letter: char| {
        letter.is_control()
            || (letter.is_whitespace() && letter != ' ')
            || UNSEEN.iter().any(|range| range.contains(&letter))
    };
    address.contains('.')
        && address.starts_with(|letter: char| letter.is_alphabetic() || letter == '_')
        && !address.ends_with('.')
        && address.len() <= 1024
        && !address.contains(MASK)
        && !address.chars().any(is_odd)
}

/// A file with values, below the folder.
fn is_values(file: &str) -> bool {
    (file.ends_with(".tfvars") || file.ends_with(".tfvars.json")) && is_below(file)
}

fn is_below(file: &str) -> bool {
    file.len() <= 1024
        && !file.starts_with(['-', '~'])
        && !file.contains(char::is_control)
        && Path::new(file).components().all(|part| matches!(part, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ask: &Ask) -> String {
        let arguments = ask.arguments(Path::new("/run/plan")).unwrap();
        arguments.join(" ".as_ref()).into_string().unwrap()
    }

    #[test]
    fn a_plan_says_only_what_there_is_to_say() {
        const FIXED: &str = "plan -input=false -json -detailed-exitcode -lock=true";
        assert_eq!(line(&Ask::default()), format!("{FIXED} -lock-timeout=10s -out=/run/plan"));
        let ask = Ask {
            scope: Scope::Only(vec![r#"module.acme["eu"].acme_disk.a["b c"]"#.to_owned()]),
            files: vec!["dev.tfvars".to_owned(), "vars/eu.tfvars.json".to_owned()],
            patience: Patience::None,
            at_once: NonZeroU8::new(4),
        };
        assert_eq!(
            line(&ask),
            format!(
                "{FIXED} -lock-timeout=0s -out=/run/plan \
                 -target=module.acme[\"eu\"].acme_disk.a[\"b c\"] -var-file=dev.tfvars \
                 -var-file=vars/eu.tfvars.json -parallelism=4"
            )
        );
        let replacing = Scope::Replacing(vec!["acme_disk.a".to_owned(), "acme_disk.b".to_owned()]);
        let ask = Ask { scope: replacing, patience: Patience::Long, ..Ask::default() };
        assert!(line(&ask).ends_with(
            "-lock-timeout=5m -out=/run/plan -replace=acme_disk.a -replace=acme_disk.b"
        ));
        let ask = Ask { scope: Scope::Destroy, ..Ask::default() };
        assert!(line(&ask).ends_with("-out=/run/plan -destroy"));
        let files = vec!["dev.tfvars".to_owned()];
        let ask = Ask { scope: Scope::Drift, files, ..Ask::default() };
        assert_eq!(
            line(&ask),
            format!("{FIXED} -lock-timeout=10s -out=/run/plan -refresh-only -var-file=dev.tfvars")
        );
    }

    #[test]
    fn an_init_takes_files_and_never_a_setting() {
        let line = |files: &[&str]| {
            let files: Vec<String> = files.iter().map(|it| (*it).to_owned()).collect();
            init(&files).map(|it| it.join(" ".as_ref()).into_string().unwrap())
        };
        assert_eq!(
            line(&["dev.s3.tfbackend", "backend/eu.hcl"]).unwrap(),
            "init -input=false -json -lockfile=readonly -backend-config=dev.s3.tfbackend \
             -backend-config=backend/eu.hcl"
        );
        for file in [
            "",
            "key=acme-hunter2",
            "key=acme.tfbackend",
            "../dev.tfbackend",
            "/dev.tfbackend",
            "-reconfigure.tfbackend",
            "main.tf",
            ".terraform.lock.hcl",
            "net.tftest.hcl",
            "terragrunt.hcl",
        ] {
            assert!(matches!(line(&[file]), Err(Refused::File(it)) if it == file), "{file:?}");
        }
    }

    #[test]
    fn no_flag_comes_in_as_an_address_or_a_file() {
        let refused = |ask: Ask| ask.arguments(Path::new("/run/plan")).unwrap_err();
        let masked = format!("acme_user.a[\"{MASK}\"]");
        let long = format!("acme.{}", "a".repeat(1024));
        for address in [
            "",
            "acme",
            ".acme",
            "acme.",
            "-lock=false.a",
            " -auto.approve",
            "acme_disk.a\n-x",
            "acme_disk.a[\"\u{202e}b\"]",
            &masked,
            &long,
        ] {
            for scope in [Scope::Only, Scope::Replacing] {
                let scope = scope(vec!["acme_disk.a".to_owned(), address.to_owned()]);
                let refused = refused(Ask { scope, ..Ask::default() });
                assert!(matches!(refused, Refused::Address(it) if it == address), "{address:?}");
            }
        }
        for file in [
            "",
            "main.tf",
            "../dev.tfvars",
            "a/../../dev.tfvars",
            "./dev.tfvars",
            "/dev.tfvars",
            "~/dev.tfvars",
            "-lock=false.tfvars",
            "a\0.tfvars",
        ] {
            let refused = refused(Ask { files: vec![file.to_owned()], ..Ask::default() });
            assert!(matches!(refused, Refused::File(it) if it == file), "{file:?}");
        }
        for count in [0, Scope::MOST_ADDRESSES + 1] {
            let scope = Scope::Only(vec!["acme_disk.a".to_owned(); count]);
            let refused = refused(Ask { scope, ..Ask::default() });
            assert!(matches!(refused, Refused::Addresses(it) if it == count));
        }
    }
}
