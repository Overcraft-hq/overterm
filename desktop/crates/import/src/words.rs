use std::path::Path;

use crate::{Standing, Taken, What};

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
        What::Presets => many("task preset"),
        What::Setups => many("task setup"),
        What::Connections => many("connection"),
        What::Pages => format!("{} of browser history", many("page")),
        What::Clips => many("clipboard item"),
    }
}

fn plain(what: What) -> &'static str {
    match what {
        What::Settings => "settings",
        What::Keys => "keys",
        What::Snippets => "snippets",
        What::Layouts => "layouts",
        What::Presets => "task presets",
        What::Setups => "task setups",
        What::Connections => "connections",
        What::Pages => "browser history",
        What::Clips => "clipboard history",
    }
}

fn is_history(what: What) -> bool {
    What::HISTORIES.contains(&what)
}

pub fn unread(what: What, why: &str) -> String {
    let were = if is_history(what) { "wasn't" } else { "weren't" };
    format!("Overterm's {} {were} taken: {why}.", plain(what))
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
        let is_changed = !self.is_first && self.files.iter().any(|it| !is_history(it.0));
        let your = if is_changed { "your changed" } else { "your" };
        Some(format!("Took {your} {all} from Overterm."))
    }

    /// For who wants to see: what the settings say of agents and of production,
    /// then what went wrong.
    pub fn lines(&self) -> Vec<String> {
        let guards = self.guards.iter().map(|it| format!("What agents may do: {it}"));
        guards.chain(self.problems.iter().cloned()).collect()
    }
}

fn listed(all: &[What]) -> Option<String> {
    let (last, before) = all.split_last()?;
    let before: Vec<_> = before.iter().map(|it| plain(*it)).collect();
    Some(match &before[..] {
        [] => plain(*last).to_owned(),
        _ => format!("{} and {}", before.join(", "), plain(*last)),
    })
}

fn sentence(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
}

impl What {
    /// "Take Overterm's Keys Again"
    pub fn asks_again(self) -> String {
        let words: Vec<_> = plain(self).split(' ').map(sentence).collect();
        format!("Take Overterm's {} Again", words.join(" "))
    }

    /// Once it was done; `aside` is where the one that was here lies by now.
    pub fn is_taken_again(self, aside: Option<&Path>) -> String {
        let took = format!("Took Overterm's {}.", plain(self));
        match aside.and_then(Path::file_name) {
            _ if is_history(self) => format!("{took} What was here is still in it."),
            Some(aside) => format!("{took} Yours are kept beside them: {}.", aside.display()),
            None => took,
        }
    }
}

impl Standing {
    pub fn lines(&self) -> Vec<String> {
        let follow = listed(&self.follow).map(|it| {
            format!("{} are Overterm's, and follow it until you change them here.", sentence(&it))
        });
        let own = listed(&self.own).map(|it| match self.own[..] {
            [one] if is_history(one) => {
                format!("{} is your own here, and stays as it is.", sentence(&it))
            }
            _ => format!("{} are your own here, and stay as they are.", sentence(&it)),
        });
        let all: Vec<_> = follow.into_iter().chain(own).collect();
        if all.is_empty() { vec!["Nothing of Overterm's was found.".to_owned()] } else { all }
    }
}
