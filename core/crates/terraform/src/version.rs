//! Which Terraform a root wants: what its configuration asks, what a version
//! manager's file pins, and whether a version is one of those.

use std::cmp::Ordering;
use std::fmt;

use serde::Deserialize;

use crate::read::Error;
use crate::said;

/// `1.17.1`, or `1.18.0-rc1`.
#[derive(Clone, Debug)]
pub struct Version {
    numbers: [u64; 3],
    /// How many of them were said: a pin of `1.9` is any 1.9.
    said: usize,
    before: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        // What a build adds (`1.9.0+ent`) makes it no other version.
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (numbers, before) = match text.split_once('-') {
            Some((numbers, before)) => (numbers, Some(before)),
            None => (text, None),
        };
        let parts: Vec<&str> = numbers.split('.').collect();
        let mut numbers = [0; 3];
        if parts.len() > numbers.len() {
            return None;
        }
        for (number, part) in numbers.iter_mut().zip(&parts) {
            // A number takes a `+` of its own, a version doesn't.
            let is_number = part.bytes().all(|byte| byte.is_ascii_digit());
            *number = part.parse().ok().filter(|_| is_number)?;
        }
        Some(Self { numbers, said: parts.len(), before: before.map(str::to_owned) })
    }

    /// Whether this is what `constraint` asks for (`>= 1.5, < 2.0`), as Terraform
    /// decides it: by the numbers alone, `1.10.0-rc1` is a 1.10.0. `None` where
    /// that can't be told.
    pub fn satisfies(&self, constraint: &str) -> Option<bool> {
        let mut is_one = true;
        for term in constraint.split(',').map(str::trim).filter(|term| !term.is_empty()) {
            let signs = term.find(|letter| !"~<>=!".contains(letter)).unwrap_or(term.len());
            let (sign, wanted) = term.split_at(signs);
            let wanted = Self::parse(wanted).filter(|wanted| wanted.before.is_none())?;
            let order = self.numbers.cmp(&wanted.numbers);
            is_one &= match sign {
                "" | "=" => order.is_eq(),
                "!=" => order.is_ne(),
                ">" => order.is_gt(),
                ">=" => order.is_ge(),
                "<" => order.is_lt(),
                "<=" => order.is_le(),
                // Only the last number that is said may be higher.
                "~>" => {
                    let fixed = wanted.said - 1;
                    order.is_ge() && self.numbers[..fixed] == wanted.numbers[..fixed]
                }
                _ => return None,
            };
        }
        Some(is_one)
    }

    /// `1.17` of `1.17.1`: a state is written for one of these.
    pub fn minor(&self) -> (u64, u64) {
        (self.numbers[0], self.numbers[1])
    }

    /// Whether `pin` names this version, as far as it says one. `latest` and the
    /// like say none.
    pub fn is_pinned_by(&self, pin: &str) -> Option<bool> {
        let pin = Self::parse(pin)?;
        let is_same = self.numbers[..pin.said] == pin.numbers[..pin.said];
        Some(is_same && (pin.before.is_none() || pin.before == self.before))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let numbers = self.numbers[..self.said].iter().map(u64::to_string);
        out.write_str(&numbers.collect::<Vec<_>>().join("."))?;
        self.before.iter().try_for_each(|before| write!(out, "-{before}"))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let before = || match (&self.before, &other.before) {
            // What comes before a release is older than it.
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(one), Some(other)) => by_parts(one, other),
        };
        self.numbers.cmp(&other.numbers).then_with(before)
    }
}

/// The version of the program that `version -json` was asked of.
pub fn answered(json: &[u8]) -> Result<Version, Error> {
    #[derive(Deserialize)]
    struct Answer {
        terraform_version: Option<String>,
    }
    let answer: Answer = serde_json::from_slice(json)?;
    answer.terraform_version.and_then(|it| Version::parse(&it)).ok_or(Error::Part("version"))
}

/// `alpha.9` is older than `alpha.10`.
fn by_parts(one: &str, other: &str) -> Ordering {
    let key =
        |part: &str| (part.parse::<u64>().map_or((1, 0), |number| (0, number)), part.to_owned());
    one.split('.').map(key).cmp(other.split('.').map(key))
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Version {}

/// The files a version manager reads, in the order they are looked for in a
/// folder.
pub const FILES: [&str; 5] =
    [".terraform-version", ".opentofu-version", ".tool-versions", "mise.toml", ".mise.toml"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Terraform,
    OpenTofu,
}

/// The version that a file of the name `file` pins `tool` to.
pub fn pinned(tool: Tool, file: &str, text: &str) -> Option<String> {
    let (own, name) = match tool {
        Tool::Terraform => (".terraform-version", "terraform"),
        Tool::OpenTofu => (".opentofu-version", "opentofu"),
    };
    let lines = || text.lines().map(|line| line.split('#').next().unwrap_or_default().trim());
    let version = match file {
        file if file == own => lines().find(|line| !line.is_empty())?.to_owned(),
        ".tool-versions" => lines().find_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some(name)).then(|| words.next().map(str::to_owned))?
        })?,
        "mise.toml" | ".mise.toml" => in_mise(tool, name, text)?,
        _ => return None,
    };
    // A file of somebody's: shown, and never more of it than a version has.
    (version.len() <= 60 && !version.chars().any(char::is_control)).then_some(version)
}

/// `terraform = "1.9"` under `[tools]`, or a table or a list with it.
fn in_mise(tool: Tool, name: &str, text: &str) -> Option<String> {
    let other = match tool {
        Tool::Terraform => "aqua:hashicorp/terraform",
        Tool::OpenTofu => "aqua:opentofu/opentofu",
    };
    let file: toml::Table = text.parse().ok()?;
    let tools = file.get("tools")?.as_table()?;
    let mut version = tools.get(name).or_else(|| tools.get(other))?;
    if let Some(first) = version.as_array().and_then(|all| all.first()) {
        version = first;
    }
    version
        .as_table()
        .map_or(Some(version), |table| table.get("version"))?
        .as_str()
        .map(str::to_owned)
}

/// What a root asks for, and who asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Its `required_version`.
    pub required: Option<String>,
    pub pin: Option<Pin>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub version: String,
    /// The file's name: `.tool-versions`.
    pub file: &'static str,
}

impl Wanted {
    /// What is wrong with `version` here: `1.17.1 ≠ required ~> 1.9.0`. `None`
    /// where nothing is, or it can't be told.
    pub fn mismatch(&self, version: &Version) -> Option<String> {
        if let Some(required) = &self.required
            && version.satisfies(required) == Some(false)
        {
            let required = said::escaped(required);
            return Some(format!("{version} ≠ required {required}"));
        }
        let pin = self.pin.as_ref()?;
        (version.is_pinned_by(&pin.version) == Some(false))
            .then(|| format!("{version} ≠ {} ({})", pin.version, pin.file))
    }
}

/// What says that a root is OpenTofu's, and that terraform would read it as
/// another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTofu {
    Pinned(Pin),
    /// Its registry is in the lock file, which tofu wrote.
    Locked,
    /// It has files that terraform never reads.
    Files,
}

impl fmt::Display for OpenTofu {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Pinned(pin) if pin.file == ".opentofu-version" => {
                write!(out, "pinned in {}", pin.file)
            }
            Self::Pinned(pin) => write!(out, "tofu pinned in {}", pin.file),
            Self::Locked => out.write_str("registry.opentofu.org in its lock file"),
            Self::Files => out.write_str("it has .tofu files, which terraform doesn't read"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn a_constraint_is_read_as_terraform_reads_it() {
        let satisfies = |constraint| version("1.17.1").satisfies(constraint);
        for constraint in
            [">= 1.5, < 2.0", "~> 1.9", "~> 1", "= 1.17.1", "1.17.1", ">=1.17", "", " , "]
        {
            assert_eq!(satisfies(constraint), Some(true), "{constraint}");
        }
        for constraint in ["~> 1.9.0", "!= 1.17.1", "< 1.10", "> 1.17.1", ">= 1.5, < 1.6"] {
            assert_eq!(satisfies(constraint), Some(false), "{constraint}");
        }
        for constraint in [">= banana", "=> 1.5", "~> 1.9-rc1", ">= 1.5, x", "1.2.3.4", ">= +1"] {
            assert_eq!(satisfies(constraint), None, "{constraint}");
        }
        assert_eq!(version("1.10.0-rc1").satisfies(">= 1.10"), Some(true), "as terraform has it");
    }

    #[test]
    fn versions_are_in_order() {
        let sorted =
            ["1.9", "1.10.0-alpha.9", "1.10.0-alpha.10", "1.10.0-rc1", "1.10.0", "v1.10.1"];
        assert!(sorted.map(version).is_sorted_by(|one, next| one < next));
        assert_eq!(version("1.9"), version("1.9.0+ent"));
        assert_eq!(version("v1.9-beta2").to_string(), "1.9-beta2");
        assert!(
            ["", "1..2", "latest", "1.2.3.4", "-1", "99999999999999999999"]
                .iter()
                .all(|text| Version::parse(text).is_none())
        );
    }

    #[test]
    fn a_pin_is_as_exact_as_it_is_written() {
        let pinned = |pin| version("1.17.1").is_pinned_by(pin);
        assert_eq!(pinned("1.17"), Some(true));
        assert_eq!(pinned("1.17.1"), Some(true));
        assert_eq!(pinned("1.9.0"), Some(false));
        assert_eq!(pinned("1.17.1-rc1"), Some(false));
        assert_eq!(pinned("latest:^1.9"), None);
    }

    #[test]
    fn each_file_is_read_its_own_way() {
        let terraform = |file, text| pinned(Tool::Terraform, file, text);
        let tofu = |file, text| pinned(Tool::OpenTofu, file, text);
        assert_eq!(
            terraform(".terraform-version", "\n# ours\n1.9.3\r\n").as_deref(),
            Some("1.9.3")
        );
        let tools = "nodejs 22\r\nterraform\t1.9.0 # why\r\nopentofu 1.8.3\r\n";
        assert_eq!(terraform(".tool-versions", tools).as_deref(), Some("1.9.0"));
        assert_eq!(tofu(".tool-versions", tools).as_deref(), Some("1.8.3"));
        assert_eq!(tofu(".tool-versions", "terraform 1.9.0\n"), None);
        assert_eq!(tofu(".opentofu-version", "1.8.3\n").as_deref(), Some("1.8.3"));
        assert_eq!(tofu(".opentofu-version", "\n"), None);
        assert_eq!(tofu(".terraform-version", "1.8.3\n"), None);
        for mise in [
            "[env]\nterraform = \"x\"\n[tools]\nterraform = \"1.9\" # why",
            "[tools]\nterraform = { version = \"1.9\" }",
            "[tools]\nterraform = [\"1.9\", \"1.8\"]",
            "[tools.terraform]\nversion = '1.9'",
            "tools.\"aqua:hashicorp/terraform\" = \"1.9\"",
        ] {
            assert_eq!(terraform("mise.toml", mise).as_deref(), Some("1.9"), "{mise}");
            assert_eq!(tofu("mise.toml", mise), None, "{mise}");
        }
        let mise = "[tools]\n\"aqua:opentofu/opentofu\" = \"1.8\"";
        assert_eq!(tofu(".mise.toml", mise).as_deref(), Some("1.8"));
        for none in ["[env]\nterraform = \"1.8\"", "[tools", "[tools]\nterraform = 1", ""] {
            assert_eq!(terraform("mise.toml", none), None, "{none}");
        }
        assert_eq!(terraform(".terraform-version", &"1".repeat(100)), None);
    }

    #[test]
    fn a_program_says_which_it_is() {
        let answer = r#"{"terraform_version":"1.10.0-rc1","platform":"linux_amd64",
            "provider_selections":{},"terraform_outdated":true}"#;
        assert_eq!(answered(answer.as_bytes()).unwrap(), version("1.10.0-rc1"));
        for none in ["Terraform v1.9.0", "{}", r#"{"terraform_version":"acme-hunter2"}"#, ""] {
            let error = answered(none.as_bytes()).unwrap_err();
            assert!(!format!("{error} {error:?}").contains("hunter2"), "{none}");
        }
    }

    #[test]
    fn what_is_wrong_is_said() {
        let version = version("1.17.1");
        let mut wanted = Wanted { required: Some("~> 1.9.0".into()), pin: None };
        assert_eq!(wanted.mismatch(&version).unwrap(), "1.17.1 ≠ required ~> 1.9.0");
        wanted.required = Some(">= 1.5".into());
        assert_eq!(wanted.mismatch(&version), None);
        wanted.pin = Some(Pin { version: "1.9.0".into(), file: ".terraform-version" });
        assert_eq!(wanted.mismatch(&version).unwrap(), "1.17.1 ≠ 1.9.0 (.terraform-version)");
    }
}
