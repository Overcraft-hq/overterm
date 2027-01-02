//! What the parts of a model are called in its list.

use std::collections::HashMap;

/// A name each, none empty, no two alike.
pub fn names<'a>(of: impl Iterator<Item = &'a str>) -> Vec<String> {
    let given: Vec<String> = of
        .enumerate()
        .map(|(number, name)| match name.trim() {
            "" => format!("Part {}", number + 1),
            name => name.to_owned(),
        })
        .collect();
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for name in &given {
        counts.entry(name).or_default().0 += 1;
    }
    let mut names = Vec::with_capacity(given.len());
    for name in &given {
        let (all, seen) = counts.get_mut(&**name).expect("counted above");
        *seen += 1;
        names.push(if *all > 1 { format!("{name} ({seen})") } else { name.clone() });
    }
    names
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_name_each_and_no_two_alike() {
        let given = ["Leg", " ", "Leg", " Top "];
        assert_eq!(names(given.into_iter()), ["Leg (1)", "Part 2", "Leg (2)", "Top"]);
    }
}
