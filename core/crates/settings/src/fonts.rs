//! A font setting's family (Swift's `SettingsPageModel.fontFamily`, SET-U10):
//! what is typed is taken as the installed family spells itself, in any case,
//! or refused; and the list under the row, searched as it is typed.

/// The family `name` is, as installed — its own spelling, found in any case —,
/// or why it isn't saved. `computer` names the machine: "Mac" on one.
pub fn family<'a>(name: &str, installed: &'a [String], computer: &str) -> Result<&'a str, String> {
    let name = crate::trim_spaces(name);
    let lower = name.to_lowercase();
    match installed.iter().find(|it| it.to_lowercase() == lower) {
        Some(family) => Ok(family),
        None => Err(format!(
            "No font named “{name}” is installed on this {computer}, so it isn't saved."
        )),
    }
}

/// The families that have every word of `query` in them, in any case, in the
/// list's order: those that begin with the query first.
pub fn matching<'a>(families: &'a [String], query: &str) -> Vec<&'a str> {
    let query = crate::trim_spaces(query).to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let has = |family: &str| {
        let family = family.to_lowercase();
        words.iter().all(|word| family.contains(word))
    };
    let found = families.iter().map(String::as_str).filter(|it| has(it));
    let (first, then): (Vec<&str>, Vec<&str>) =
        found.partition(|it| it.to_lowercase().starts_with(&query));
    first.into_iter().chain(then).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> Vec<String> {
        ["JetBrains Mono", "Menlo", "SF Mono", "Fira Code", "Monaco"].map(String::from).to_vec()
    }

    #[test]
    fn a_family_is_found_in_any_case_and_spelled_as_installed() {
        let installed = installed();
        assert_eq!(family(" jetbrains MONO ", &installed, "Mac"), Ok("JetBrains Mono"));
        assert_eq!(
            family("Comic Mono", &installed, "Mac"),
            Err("No font named “Comic Mono” is installed on this Mac, so it isn't saved.".into())
        );
    }

    #[test]
    fn the_list_is_searched_by_every_word() {
        let installed = installed();
        assert_eq!(
            matching(&installed, ""),
            installed.iter().map(String::as_str).collect::<Vec<_>>()
        );
        assert_eq!(matching(&installed, "mono"), ["JetBrains Mono", "SF Mono"].to_vec());
        assert_eq!(matching(&installed, "mono jet"), ["JetBrains Mono"].to_vec());
        assert!(matching(&installed, "courier").is_empty());
    }
}
