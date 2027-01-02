//! What is asked before Argo CD or Flux is told something by one of its objects.

use overterm_command_line::quote::quoted;
use overterm_kube::change::{Asked, Change, Hold, REFRESH, REQUESTED, Steer, spoken};
use overterm_kube_detail::object::Place;
use overterm_kube_gitops::object::Role;
use overterm_kube_rows::kind::Kind;

fn is_source(place: &Place) -> bool {
    Role::of_kind(&place.kind).is_some_and(Role::is_source)
}

/// `prune and selfHeal`: what goes with it, or stays.
fn settings(asked: &Asked) -> Option<&'static str> {
    let it = asked.auto_sync()?;
    match (it.prunes, it.heals) {
        (true, true) => Some("prune and selfHeal"),
        (true, false) => Some("prune"),
        (false, true) => Some("selfHeal"),
        (false, false) => None,
    }
}

/// The title, what it does, and the button.
pub fn question(asked: &Asked, steer: Steer, on: bool) -> (String, Vec<String>, &'static str) {
    let place = asked.place();
    let object = spoken(place);
    let (title, lines, button) = match (steer, on) {
        (Steer::Reconcile, _) => {
            let more = if is_source(place) {
                ": its source is fetched again."
            } else {
                ". Its source isn't fetched first: Reconcile with Source in a Tab does that."
            };
            let does = format!(
                "Flux's controller is asked to reconcile it at once rather than at its next \
                 interval — the {REQUESTED} annotation set to now, as flux reconcile sets it{more}"
            );
            (format!("Reconcile {object} now?"), vec![does], "Reconcile")
        }
        (Steer::Force, _) => (
            format!("Force {object}'s next install or upgrade?"),
            vec![
                "The reconcile.fluxcd.io/forceAt and reconcile.fluxcd.io/requestedAt annotations \
                 set to now, as flux reconcile helmrelease --force sets them: helm-controller \
                 installs or upgrades it once, whatever its remediation says."
                    .to_owned(),
                "A failed release is tried again. Then it reconciles as before.".into(),
            ],
            "Force",
        ),
        (Steer::Refresh, _) => (
            format!("Refresh {object}?"),
            vec![format!(
                "Argo CD compares it with its source again now rather than at its next poll — the \
                 {REFRESH}=normal annotation, which Argo CD takes away once done. Nothing is \
                 synced by it, unless auto-sync is on and it is out of sync."
            )],
            "Refresh",
        ),
        (Steer::HardRefresh, _) => (
            format!("Hard refresh {object}?"),
            vec![
                format!(
                    "Argo CD renders its manifests again, its repo server's cache skipped, and \
                     compares them with what runs — the {REFRESH}=hard annotation, as argocd app \
                     get --hard-refresh sets it. Nothing is synced by it, unless auto-sync is on \
                     and it is out of sync."
                ),
                "That is slow and costly on a large app or a busy repo server.".into(),
            ],
            "Hard Refresh",
        ),
        (Steer::AutoSync, false) => {
            let with = match settings(asked) {
                Some(it) => format!(
                    " Its {it} settings go with it: turned on again here, auto-sync has neither."
                ),
                None => String::new(),
            };
            (
                format!("Turn off auto-sync of {object}?"),
                vec![
                    "spec.syncPolicy.automated is taken away, as argocd app set --sync-policy \
                     none does: Argo CD then syncs it only when asked."
                        .to_owned(),
                    format!(
                        "Argo CD no longer deploys what is pushed to git, nor puts back what is \
                         changed by hand, until auto-sync is on again.{with} If the Application \
                         itself comes from git (an app of apps), its parent may put auto-sync back."
                    ),
                ],
                "Turn Off",
            )
        }
        (Steer::AutoSync, true) => {
            let does = match asked.auto_sync() {
                Some(_) => {
                    "spec.syncPolicy.automated.enabled is set true again, its prune and selfHeal \
                     as they were."
                }
                None => {
                    "spec.syncPolicy.automated is set, empty, as argocd app set --sync-policy \
                     automated sets it: prune and selfHeal off."
                }
            };
            let stays = match (asked.auto_sync(), settings(asked)) {
                (_, Some(it)) => format!(" With {it}, as it says."),
                (Some(_), None) => String::new(),
                (None, _) => " Prune and selfHeal stay off: argocd app set --auto-prune and \
                              --self-heal turn them on."
                    .into(),
            };
            (
                format!("Turn on auto-sync of {object}?"),
                vec![
                    does.to_owned(),
                    format!(
                        "Argo CD syncs it from git at once if it is out of sync, then whenever git \
                         changes.{stays}"
                    ),
                ],
                "Turn On",
            )
        }
        (Steer::Terminate, _) => (
            format!("Terminate {object}'s operation?"),
            vec![
                "Its running operation's phase is set to Terminating, as argocd app terminate-op \
                 does: Argo CD stops it and applies nothing more of it. Nothing applied so far is \
                 undone."
                    .to_owned(),
                "The app is left part synced until the next sync, and a hook it started may still \
                 be running."
                    .into(),
            ],
            "Terminate",
        ),
    };
    (title, lines, button)
}

/// The same of Flux standing still, or going on.
pub fn held(place: &Place, on: bool) -> (String, Vec<String>, &'static str) {
    let object = spoken(place);
    if !on {
        let does = "spec.suspend set false and a reconcile asked at once \
                    (reconcile.fluxcd.io/requestedAt), as flux resume does: what changed in its \
                    source meanwhile is applied now.";
        let title = format!("Resume Flux's reconciliation of {object}?");
        return (title, vec![does.into()], "Resume");
    }
    let does = if is_source(place) {
        "Flux fetches nothing more from it until it is resumed; what it feeds keeps the revision it \
         has."
    } else {
        "Flux applies nothing more to it until it is resumed; what it made keeps running."
    };
    let lines = vec![
        format!("{does} spec.suspend set true, as flux suspend sets it."),
        "While it is suspended Flux applies nothing from its source, and puts back nothing changed \
         by hand."
            .into(),
    ];
    (format!("Suspend Flux's reconciliation of {object}?"), lines, "Suspend")
}

/// `kustomization`, `source git`: what `flux` calls it.
fn flux(kind: &Kind) -> Option<&'static str> {
    Role::of_kind(kind)?.flux()
}

/// What the tools' own programs would be told for the same.
pub fn equals(asked: &Asked) -> Option<Option<String>> {
    Some(match asked.change() {
        Change::Hold { hold: Hold::Flux, on } => line(asked, None, on),
        Change::Steer { steer, on } => line(asked, Some(steer), on),
        _ => return None,
    })
}

/// None for a name that would be read as an option.
fn line(asked: &Asked, steer: Option<Steer>, on: bool) -> Option<String> {
    let (place, context) = (asked.place(), quoted(&asked.context().name));
    let namespace = quoted(place.namespace.as_deref()?);
    let name = Some(&place.name).filter(|it| !it.starts_with('-')).map(|it| quoted(it))?;
    let of_flux = |verb: &str, more: &str| {
        let what = flux(&place.kind)?;
        Some(format!("flux {verb} {what} {name}{more} --context {context} -n {namespace}"))
    };
    let what = quoted(&place.kind.to_string());
    let Some(steer) = steer else {
        return of_flux(if on { "suspend" } else { "resume" }, "");
    };
    let kubectl = format!("kubectl --context {context} -n {namespace}");
    let refresh = |word| format!("{kubectl} annotate {what} {name} {REFRESH}={word} --overwrite");
    match steer {
        Steer::Reconcile => of_flux("reconcile", ""),
        Steer::Force => of_flux("reconcile", " --force"),
        Steer::Refresh => Some(refresh("normal")),
        Steer::HardRefresh => Some(refresh("hard")),
        Steer::AutoSync => {
            let patch = quoted(&asked.sets()?);
            Some(format!("{kubectl} patch {what} {name} --type=merge -p {patch}"))
        }
        Steer::Terminate => Some(format!(
            "argocd app terminate-op {name} --app-namespace {namespace} --core --kube-context {context}"
        )),
    }
}
