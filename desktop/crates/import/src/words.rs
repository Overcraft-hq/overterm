use crate::{Taken, What};

/// What it is called to a person, `count` of them.
fn named(what: What, count: usize) -> String {
    let many = |one: &str| match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    };
    match what {
        What::Settings => "settings".to_owned(),
        What::Keys => "keys".to_owned(),
        What::Snippets => many("snippet"),
        What::Layouts => many("layout"),
        What::Connections => many("connection"),
    }
}

fn plain(what: What) -> &'static str {
    match what {
        What::Settings => "settings",
        What::Keys => "keys",
        What::Snippets => "snippets",
        What::Layouts => "layouts",
        What::Connections => "connections",
    }
}

pub fn unread(what: What, why: &str) -> String {
    format!("Overterm's {} weren't taken: {why}.", plain(what))
}

pub fn unwritten(what: What, why: &str) -> String {
    format!("Overterm's {} couldn't be written here: {why}.", plain(what))
}

pub fn untold(why: &str) -> String {
    format!("Overterm's tabs couldn't be read: {why}.")
}

pub fn forgotten(why: &str) -> String {
    format!("What was taken from Overterm couldn't be written down: {why}.")
}

impl Taken {
    /// For the corner, once: "Took your settings, keys, 14 snippets and 6
    /// connections from Overterm." None when there is nothing to say.
    pub fn says(&self) -> Option<String> {
        let files = self.files.iter().filter(|it| it.1 > 0);
        let names: Vec<String> = files.map(|(what, count)| named(*what, *count)).collect();
        let (last, before) = names.split_last()?;
        let all = match before {
            [] => last.clone(),
            _ => format!("{} and {last}", before.join(", ")),
        };
        // What was taken before was changed there since.
        let your = if self.is_first { "your" } else { "your changed" };
        Some(format!("Took {your} {all} from Overterm."))
    }

    /// For who wants to see: a line for each file, then what the settings say of
    /// agents and of production, then what went wrong.
    pub fn lines(&self) -> Vec<String> {
        let files = self.files.iter().map(|(what, count)| match what {
            What::Settings | What::Keys => format!("{}: {count} set", what.name()),
            _ => format!("{}: {}", what.name(), named(*what, *count)),
        });
        let guards = self.guards.iter().map(|it| format!("What agents may do: {it}"));
        files.chain(guards).chain(self.problems.iter().cloned()).collect()
    }
}
