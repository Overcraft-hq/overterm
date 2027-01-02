//! A saved command of the person's that is about an object: `${context}`, `${namespace}`,
//! `${pod}`, `${container}`, `${name}` and `${kind}` in it are filled from the row that it is
//! chosen on, each as one word of the shell that reads it.
//!
//! It is their own command, run with their own rights in a terminal of theirs.

use crate::object::Place;

pub const NAMES: [&str; 6] = ["context", "namespace", "pod", "container", "name", "kind"];

/// A command, and what its names stand for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub command: String,
    pub values: Vec<(&'static str, String)>,
}

/// Those of [`NAMES`] that `command` has.
pub fn uses(command: &str) -> Vec<&'static str> {
    NAMES.into_iter().filter(|it| command.contains(&format!("${{{it}}}"))).collect()
}

/// The namespace that it is run in: the object's, a namespace's own name, else the one that
/// shows.
pub fn namespace(place: &Place, shown: Option<&str>) -> Option<String> {
    if place.is("", "namespaces") {
        return Some(place.name.clone());
    }
    place.namespace.clone().or_else(|| shown.map(ToOwned::to_owned))
}

/// Whether it is about an object like that one: a pod's names only on a pod, a namespace's
/// only where there is one.
pub fn is_for(command: &str, place: &Place, shown: Option<&str>) -> bool {
    let used = uses(command);
    let wants = |name| used.contains(&name);
    !used.is_empty()
        && (place.is_pod() || !(wants("pod") || wants("container")))
        && (!wants("namespace") || namespace(place, shown).is_some())
}

impl Filled {
    /// `kind`: as `kubectl` is told it.
    pub fn new(
        command: &str,
        context: &str,
        kind: String,
        place: &Place,
        shown: Option<&str>,
    ) -> Self {
        let mut values =
            vec![("context", context.to_owned()), ("name", place.name.clone()), ("kind", kind)];
        values.extend(namespace(place, shown).map(|it| ("namespace", it)));
        values.extend(place.is_pod().then(|| ("pod", place.name.clone())));
        Self { command: command.to_owned(), values }
    }

    /// One that it names and nobody knows here.
    pub fn missing(&self) -> Option<&'static str> {
        uses(&self.command).into_iter().find(|name| self.value(name).is_none())
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values.iter().find(|it| it.0 == name).map(|it| &*it.1)
    }

    /// The line, each value as `word` writes it for a shell. In one pass: a value that has
    /// `${name}` in it stays as it is.
    ///
    /// None where a shell can't write a value; and where one that isn't plain stands within
    /// quotes of the command's own, which a second pair would end.
    pub fn line(&self, word: impl Fn(&str) -> Option<String>) -> Option<String> {
        let (mut line, mut rest) = (String::new(), &*self.command);
        let mut quote = None;
        while let Some(letter) = rest.chars().next() {
            let named = rest.strip_prefix("${").and_then(|it| it.split_once('}'));
            if let Some((name, after)) = named
                && NAMES.contains(&name)
                && let Some(value) = self.value(name)
            {
                match quote {
                    None => line += &word(value)?,
                    Some(_) if is_plain(value) => line += value,
                    Some(_) => return None,
                }
                rest = after;
                continue;
            }
            line.push(letter);
            rest = &rest[letter.len_utf8()..];
            match (quote, letter) {
                // The next one is only itself.
                (None | Some('"'), '\\') => {
                    if let Some(next) = rest.chars().next() {
                        line.push(next);
                        rest = &rest[next.len_utf8()..];
                    }
                }
                (None, '\'' | '"') => quote = Some(letter),
                (Some(open), _) if open == letter => quote = None,
                _ => {}
            }
        }
        Some(line)
    }
}

/// Nothing in it means anything to a shell.
fn is_plain(value: &str) -> bool {
    value.chars().all(|it| it.is_ascii_alphanumeric() || "@+:./-_".contains(it))
}

#[cfg(test)]
mod tests {
    use overterm_kube_rows::kind::Kind;

    use super::*;

    fn word(it: &str) -> Option<String> {
        let is_one = !it.contains('\n');
        is_one.then(|| if is_plain(it) { it.into() } else { format!("'{it}'") })
    }

    fn pod() -> Place {
        Place::new(Kind::pods(), "Pod", Some("shop"), "cart-0")
    }

    fn filled(command: &str, context: &str) -> Option<String> {
        Filled::new(command, context, "po".into(), &pod(), None).line(word)
    }

    #[test]
    fn a_command_is_filled_from_an_object() {
        let line = "kubectl --context ${context} -n ${namespace} get ${kind} ${name} ${HOME}";
        let wanted = "kubectl --context dev -n shop get po cart-0 ${HOME}";
        assert_eq!(filled(line, "dev").unwrap(), wanted);
        assert_eq!(filled("a ${context}", "x ${name}").unwrap(), "a 'x ${name}'");
        // Within its own quotes only what is plain, for a second pair would end them.
        assert_eq!(
            filled("a \"-n ${namespace}\" '${pod}'", "dev").unwrap(),
            "a \"-n shop\" 'cart-0'"
        );
        assert_eq!(filled("a \"${context}\"", "$(id)"), None);
        assert_eq!(filled("a \\\"${context}", "$(id)").unwrap(), "a \\\"'$(id)'");
        assert_eq!(filled("a '\\' ${context}", "$(id)").unwrap(), "a '\\' '$(id)'");
        assert_eq!(filled("a ${context}", "a\nb"), None);
        assert_eq!(filled("a \\${context}", "$(id)").unwrap(), "a \\${context}");
    }

    #[test]
    fn a_command_is_offered_where_it_can_be_filled() {
        let node = Place::new(Kind::new("", "v1", "nodes", false), "Node", None, "one");
        assert!(!is_for("kubectl get pods {{name}} ${HOME}", &pod(), None));
        assert!(is_for("stern ${pod} -c ${container}", &pod(), None));
        assert!(!is_for("stern ${pod}", &node, Some("shop")));
        assert!(is_for("x ${name}", &node, None) && !is_for("x ${namespace}", &node, None));
        assert!(is_for("x ${namespace}", &node, Some("shop")));
        let space = Place::new(Kind::new("", "v1", "namespaces", false), "Namespace", None, "shop");
        assert_eq!(namespace(&space, Some("other")).as_deref(), Some("shop"));
        let mut it = Filled::new("x ${container}", "dev", "po".into(), &pod(), None);
        assert_eq!(it.missing(), Some("container"));
        it.values.push(("container", "web".into()));
        assert_eq!((it.missing(), it.line(word).as_deref()), (None, Some("x web")));
    }
}
