//! Work that an agent hands back to the person (`request_action`): one of a closed list
//! of things that only he may do.
//!
//! The card is Overterm's and has no word of the agent's: it is made of the kind and of
//! what Overterm itself found, a Terraform root in the pane's checkout or a port's
//! number. Its button opens that page's own way to do it, with every question it has.
//! Nothing runs from the card.

use serde_json::{Map, Value};

use crate::shown;

/// What the tool was called with, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// The root's path in the pane's checkout, still to be found there; `None`: its only
    /// one.
    Terraform {
        does: Terraform,
        root: Option<String>,
    },
    FreePort(u16),
    StopLeftBehind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terraform {
    Init,
    Plan,
}

/// The kinds by the names that agents use.
pub const KINDS: [&str; 4] = ["terraform_init", "terraform_plan", "free_port", "stop_left_behind"];

/// At most so many wait for the person at once from one pane.
pub const PER_PANE: usize = 2;

impl Wanted {
    /// Else what is wrong with it, for the agent. Nothing that isn't known is passed
    /// over: an agent would take its own words for shown.
    pub fn read(arguments: &Map<String, Value>) -> Result<Self, String> {
        if let Some(other) =
            arguments.keys().find(|name| !["kind", "root", "port"].contains(&name.as_str()))
        {
            return Err(format!(
                "request_action takes kind, root and port only — not “{}”: the card's words are \
                 Overterm's.",
                shown::line(other)
            ));
        }
        let kind = arguments.get("kind").and_then(Value::as_str).unwrap_or_default();
        let without = |names: &[&str], says: &str| match names
            .iter()
            .any(|name| arguments.contains_key(*name))
        {
            true => Err(format!("{kind} takes no {says}.")),
            false => Ok(()),
        };
        match kind {
            "terraform_init" | "terraform_plan" => {
                without(&["port"], "port")?;
                let root = arguments.get("root").map(|root| root.as_str().ok_or(()));
                let root = root.transpose().map_err(|()| {
                    format!(
                        "{kind}'s root is the root's path in your checkout, as tf_roots lists it."
                    )
                })?;
                let does = if kind == "terraform_init" { Terraform::Init } else { Terraform::Plan };
                Ok(Self::Terraform { does, root: root.map(str::to_owned) })
            }
            "free_port" => {
                without(&["root"], "root")?;
                // JSON knows one kind of number: 3000.0 is one of these too.
                let port = arguments.get("port").and_then(Value::as_f64);
                let port = port.filter(|it| it.fract() == 0.0 && (1.0..=65535.0).contains(it));
                let port = port.ok_or("free_port needs “port”: a number from 1 to 65535.")?;
                Ok(Self::FreePort(port as u16))
            }
            "stop_left_behind" => {
                without(&["root", "port"], "root or port").map(|()| Self::StopLeftBehind)
            }
            _ => Err(format!("request_action's kind is one of: {}.", KINDS.join(", "))),
        }
    }
}

/// The card for it, with what Overterm found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandBack {
    Terraform {
        does: Terraform,
        /// As the Terraform panel says it: `infra/prod · Production`.
        root: String,
        /// The person marked it so.
        is_production: bool,
        /// The checkout's folder.
        checkout: String,
    },
    FreePort(u16),
    StopLeftBehind {
        checkout: Option<String>,
    },
}

/// The card's other button.
pub const NOT_NOW: &str = "Not Now";
/// What the agent is told when he chose that.
pub const DECLINED: &str = "The person chose Not Now: nothing was opened. Don't ask again for the \
    same thing in this turn.";
pub const TOO_MANY: &str = "This pane already has 2 requests waiting for the person: wait for an \
    answer before handing back more.";
/// The pane works somewhere else than when the card was made. A root of the same name
/// there is another one.
pub const MOVED: &str = "Your pane moved to another checkout while the card waited: nothing was \
    opened. Ask again from there.";

impl HandBack {
    pub fn title(&self) -> String {
        let what = match self {
            Self::Terraform { does: Terraform::Init, is_production: false, .. } => {
                "init a Terraform root"
            }
            Self::Terraform { does: Terraform::Init, .. } => "init a production Terraform root",
            Self::Terraform { is_production: false, .. } => "plan a Terraform root",
            Self::Terraform { .. } => "plan a production Terraform root",
            Self::FreePort(port) => return format!("An agent asks you to free port {port}"),
            Self::StopLeftBehind { .. } => "stop what was left running",
        };
        format!("An agent asks you to {what}")
    }

    /// What it is about.
    pub fn scope(&self) -> Option<String> {
        match self {
            Self::Terraform { root, is_production, checkout, .. } => {
                let production = if *is_production { "PRODUCTION · " } else { "" };
                Some(format!("{production}{} — {}", shown::line(root), shown::line(checkout)))
            }
            Self::FreePort(_) => None,
            Self::StopLeftBehind { checkout } => checkout.as_deref().map(shown::line),
        }
    }

    /// What its button does, which is never the thing itself.
    pub fn detail(&self) -> String {
        match self {
            Self::Terraform { does: Terraform::Init, .. } => {
                "Opens Init… for this root: Overterm shows what init will fetch, and you press \
                 Init yourself. Nothing runs from this card."
                    .into()
            }
            Self::Terraform { is_production, .. } => {
                let asked = match is_production {
                    true => " — production's first plan is asked, as always",
                    false => "",
                };
                format!(
                    "Opens this root in the Terraform panel, where you press Plan \
                     yourself{asked}. Nothing runs from this card."
                )
            }
            Self::FreePort(port) => format!(
                "Opens Activity's Free :{port}: who holds it is read again, the question says what \
                 letting it go stops, and you press it. Nothing is stopped from this card."
            ),
            Self::StopLeftBehind { .. } => {
                "Opens Activity's Left Behind for this tab: you see what agents' runs left running \
                 and choose what to stop. Nothing is stopped from this card."
                    .into()
            }
        }
    }

    pub fn button(&self) -> String {
        match self {
            Self::Terraform { does: Terraform::Init, .. } => "Open Init…".into(),
            Self::Terraform { .. } => "Open Root".into(),
            Self::FreePort(port) => format!("Open Free :{port}…"),
            Self::StopLeftBehind { .. } => "Open Left Behind".into(),
        }
    }

    /// What the agent is told when the person opened it, which says nothing of whether he
    /// did it.
    pub fn opened(&self) -> String {
        match self {
            Self::Terraform { does: Terraform::Init, root, .. } => format!(
                "The person opened Init for {}. Whether they run it is theirs; tf_roots will say \
                 once it's initialized.",
                shown::line(root)
            ),
            Self::Terraform { root, .. } => format!(
                "The person opened {} in the Terraform panel. Whether they plan it is theirs; if \
                 they do, tf_run_status lists the run.",
                shown::line(root)
            ),
            Self::FreePort(port) => format!(
                "The person opened Free :{port}. Whether they free it is theirs; port_holder says \
                 who holds it now."
            ),
            Self::StopLeftBehind { .. } => {
                "The person opened Left Behind. What they stop is theirs; proc_left_behind says \
                 what still runs."
                    .into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(arguments: Value) -> Result<Wanted, String> {
        Wanted::read(arguments.as_object().unwrap())
    }

    #[test]
    fn only_what_is_known_is_taken() {
        let terraform = |does, root: Option<&str>| {
            Ok(Wanted::Terraform { does, root: root.map(str::to_owned) })
        };
        assert_eq!(read(json!({"kind": "terraform_init"})), terraform(Terraform::Init, None));
        assert_eq!(
            read(json!({"kind": "terraform_plan", "root": "infra/prod"})),
            terraform(Terraform::Plan, Some("infra/prod"))
        );
        assert_eq!(read(json!({"kind": "free_port", "port": 3000})), Ok(Wanted::FreePort(3000)));
        assert_eq!(
            read(json!({"kind": "free_port", "port": 65535.0})),
            Ok(Wanted::FreePort(65535))
        );
        assert_eq!(read(json!({"kind": "stop_left_behind"})), Ok(Wanted::StopLeftBehind));
        for (arguments, why) in [
            (json!({}), "kind is one of: terraform_init, terraform_plan, free_port"),
            (json!({"kind": "terraform_apply"}), "kind is one of"),
            (json!({"kind": 4}), "kind is one of"),
            (json!({"kind": "stop_left_behind", "why": "it's fine"}), "not “why”"),
            (json!({"kind": "terraform_plan", "root": 4}), "terraform_plan's root is"),
            (json!({"kind": "terraform_plan", "port": 4}), "terraform_plan takes no port."),
            (json!({"kind": "free_port", "port": 3000, "root": "a"}), "free_port takes no root."),
            (json!({"kind": "stop_left_behind", "port": 1}), "takes no root or port."),
            (json!({"kind": "free_port"}), "a number from 1 to 65535"),
            (json!({"kind": "free_port", "port": 0}), "a number from 1 to 65535"),
            (json!({"kind": "free_port", "port": 65536}), "a number from 1 to 65535"),
            (json!({"kind": "free_port", "port": 80.5}), "a number from 1 to 65535"),
            (json!({"kind": "free_port", "port": "80"}), "a number from 1 to 65535"),
        ] {
            let said = read(arguments.clone()).unwrap_err();
            assert!(said.contains(why), "{arguments}: {said}");
        }
    }

    #[test]
    fn a_card_says_what_its_button_opens() {
        let plan = |is_production| HandBack::Terraform {
            does: Terraform::Plan,
            root: "infra/prod\u{202e}".into(),
            is_production,
            checkout: "shop".into(),
        };
        let (production, other) = (plan(true), plan(false));
        assert_eq!(production.title(), "An agent asks you to plan a production Terraform root");
        assert_eq!(other.title(), "An agent asks you to plan a Terraform root");
        assert_eq!(production.scope().unwrap(), r"PRODUCTION · infra/prod\u{202E} — shop");
        assert_eq!(other.scope().unwrap(), r"infra/prod\u{202E} — shop");
        assert!(production.detail().contains("first plan is asked"));
        assert!(!other.detail().contains("first plan"));

        let port = HandBack::FreePort(3000);
        assert_eq!(port.title(), "An agent asks you to free port 3000");
        assert_eq!((port.scope(), port.button()), (None, "Open Free :3000…".into()));
        let left = HandBack::StopLeftBehind { checkout: Some("shop".into()) };
        assert_eq!(left.scope().as_deref(), Some("shop"));
        for card in [production, other, port, left] {
            assert!(card.detail().contains("from this card"), "{card:?}");
            assert!(card.opened().starts_with("The person opened "), "{card:?}");
        }
        assert!(TOO_MANY.contains(&format!("{PER_PANE} requests")));
    }
}
