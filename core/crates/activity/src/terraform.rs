//! Which terraforms run on this computer, for whoever is about to take a state's lock
//! away from one. Read when it is asked for, past the sampler: a reading of a second ago
//! may not have the one that matters.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use overterm_platform::Unanswered;
use overterm_terraform::command::{Command, may_be, of_process};
use overterm_terraform::running::{Process, Running, Selects};

use crate::entries::{self, Entry};
use crate::process::Id;
use crate::system::{System, Wants};

/// The names that are read of an environment here. Of no other entry anything leaves this
/// crate, and not that it is there.
pub const NAMES: [&str; 2] = ["TF_WORKSPACE", "TF_DATA_DIR"];

/// How long the folders may take. The disk that one is on may not answer for minutes.
const DEADLINE: Duration = Duration::from_secs(1);

/// What an environment says of the state that a terraform is on. `None` where nobody can
/// tell, for it is too long.
#[cfg(any(unix, test))]
pub(crate) fn selects(environment: &[u8]) -> Option<Selects> {
    of(entries::of(environment, &NAMES))
}

/// The same of Windows' two bytes to a letter.
#[cfg(any(windows, test))]
pub(crate) fn selects_wide(environment: &[u16]) -> Option<Selects> {
    of(entries::of_wide(environment, &NAMES)?)
}

fn of([workspace, data_dir]: [Entry; 2]) -> Option<Selects> {
    let said = |entry| match entry {
        // Terraform takes an empty one for none.
        Entry::Said(said) => Some((!said.is_empty()).then_some(said)),
        Entry::Missing => Some(None),
        Entry::TooLong => None,
    };
    Some(Selects { workspace: said(workspace)?, data_dir: said(data_dir)? })
}

/// Those that run now. `None` where the system doesn't list its processes.
///
/// Of this user's the command is read from its words as they are, for a long path may be
/// masked as a key, and only the places it names are kept of them
/// ([`Command`](overterm_terraform::command::Command)). Of another user's nothing is read
/// but the list, which has its name.
///
/// It takes up to a second: not for the interface's thread.
pub fn running(system: &Arc<dyn System>) -> Option<Running> {
    let user = system.user();
    let mut running = Running::default();
    let mut own = Vec::new();
    for listed in system.processes()? {
        let process = listed.process;
        let name = &process.short_name;
        if process.is_zombie() || !may_be(name) {
            continue;
        }
        if process.is_own(user) {
            own.extend(command(&**system, process.id, name));
        } else if is_tool(name) {
            running.of_others.push(process.pid());
        }
    }
    let mut folders = folders(system, own.iter().map(|(id, ..)| *id).collect());
    running.own = own
        .into_iter()
        .map(|(id, command, selects)| {
            let folder = folders.remove(&id).map(Into::into);
            Process { number: id.pid, command, folder, selects }
        })
        .collect();
    Some(running)
}

fn is_tool(name: &str) -> bool {
    of_process(&[name.to_owned()]).is_some()
}

/// What it does, if it is one.
fn command(system: &dyn System, id: Id, name: &str) -> Option<(Id, Command, Option<Selects>)> {
    let wants = Wants { command: true, terraform: true, ..Wants::default() };
    let read = system.arguments(id, wants);
    let command = match &read.command {
        Some(words) => words.terraform(name)?,
        // Its words can't be read, or it has just ended: it may do anything.
        None => Command { is_unsettled: true, ..of_process(&[name.to_owned()])? },
    };
    // macOS leaves the environment out where it is a program of its own, and doesn't say so.
    let is_hidden = system.identity(id).signing.is_some_and(|signing| signing.restricted);
    Some((id, command, read.terraform.filter(|_| !is_hidden)))
}

/// The folders that are being asked for: whoever looks every few seconds, at a disk that
/// doesn't answer, would leave a thread behind each time.
static ASKED: LazyLock<Unanswered<(usize, Id), Option<String>>> =
    LazyLock::new(Unanswered::default);

/// Where they work, as far as that was told in time. Each is asked on a thread of its own.
fn folders(system: &Arc<dyn System>, ids: Vec<Id>) -> HashMap<Id, String> {
    if !system.tells_folders() {
        return HashMap::new();
    }
    let computer = system.computer();
    let asked = system.clone();
    let reads = move |(_, id): &(usize, Id)| asked.folder(*id);
    let told = ASKED.ask(ids.into_iter().map(|id| (computer, id)), DEADLINE, reads);
    told.into_iter().filter_map(|((_, id), folder)| Some((id, folder?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{Computer, Program};
    use crate::process::Os;

    const SECRET: &str = "acme-hunter2";

    /// `NAME=value` and more, on one system's bytes and on Windows' two to a letter.
    fn both(entries: &[&str]) -> [Option<Selects>; 2] {
        let block: String = entries.iter().map(|entry| format!("{entry}\0")).collect();
        let wide: Vec<u16> = block.encode_utf16().chain([0]).collect();
        [selects(block.as_bytes()), selects_wide(&wide)]
    }

    #[test]
    fn two_names_are_read_and_nothing_of_any_other() {
        let token = format!("TF_TOKEN_acme={SECRET}");
        let own = format!("TF_WORKSPACES={SECRET}");
        let found = both(&["A=b", &token, &own, "TF_WORKSPACE=live", "TF_DATA_DIR=/work/data"]);
        for found in found {
            let selects = found.unwrap();
            assert_eq!(selects.workspace.as_deref(), Some("live"));
            assert_eq!(selects.data_dir.as_deref(), Some("/work/data"));
            assert!(!format!("{selects:?}").contains(SECRET));
        }
        // An empty one is none, to Terraform too.
        assert_eq!(
            both(&["A=b", "TF_WORKSPACE="]),
            [Some(Selects::default()), Some(Selects::default())]
        );
        let long = format!("TF_WORKSPACE={}", "a".repeat(entries::LONGEST + 1));
        assert_eq!(both(&["A=b", &long]), [None, None], "it isn't said to have none");
        // Git's own programs on Windows.
        assert_eq!(selects_wide(&"PATH=a\0MSYSTEM=b\0\0".encode_utf16().collect::<Vec<_>>()), None);
    }

    fn computer(os: Os) -> (Computer, Arc<dyn System>) {
        let computer = Computer::new(os);
        (computer.clone(), Arc::new(computer))
    }

    #[test]
    fn this_users_are_read_and_another_users_are_counted() {
        for os in [Os::Mac, Os::Linux, Os::Windows] {
            let (computer, system) = computer(os);
            let line = format!("/bin/terraform -chdir=envs/live apply -var=password={SECRET}");
            let apply = Program::new(10, 1, "terraform").words(&line).folder("/work/acme");
            computer.add(apply.workspace("live"));
            computer.add(Program::new(11, 1, "bash").words("bash /work/bin/tofu plan"));
            computer.add(Program::new(12, 1, "bash").words("bash -l"));
            computer.add(Program::new(13, 1, "vim").words("vim terraform"));
            let provider = "terraform-provider-acme_v5";
            computer.add(Program::new(14, 10, provider).words(provider));
            computer.add(Program::new(15, 1, "terraform").words("terraform apply").root());
            computer.add(Program::new(16, 1, "bash").root());

            let running = running(&system).unwrap();
            let [apply, plan] = &running.own[..] else { panic!("{running:?}") };
            assert_eq!((apply.number, plan.number), (10, 11));
            assert_eq!(apply.command.folder.as_deref(), Some("envs/live"));
            assert_eq!(apply.command.operation.as_deref(), Some("apply"));
            assert_eq!(apply.folder.as_deref(), Some("/work/acme".as_ref()));
            assert_eq!(apply.selects.as_ref().unwrap().workspace.as_deref(), Some("live"));
            assert_eq!((&*plan.command.tool, &plan.folder), ("tofu", &None));
            assert_eq!(running.of_others, [15]);
            assert!(!format!("{running:?}").contains(SECRET));
            // Whose words and environment were asked for: this user's three.
            assert_eq!(computer.asked("arguments"), 3);
        }
    }

    #[test]
    fn what_cant_be_read_isnt_said_to_be_nothing() {
        let (computer, system) = computer(Os::Mac);
        let mut hidden = Program::new(10, 1, "terraform");
        (hidden.words, hidden.terraform) = (None, None);
        computer.add(hidden);
        computer.add(Program::new(11, 1, "terraform").words("./tf-1.17 apply"));
        let mut apples = Program::new(12, 1, "sh").words("sh /work/bin/terraform plan");
        apples.signing = Some(crate::process::Signing { system: true, restricted: true });
        computer.add(apples);
        let running = running(&system).unwrap();
        let [hidden, renamed, script] = &running.own[..] else { panic!("{running:?}") };
        assert!(hidden.command.may_lock() && hidden.command.is_unsettled);
        assert_eq!(hidden.selects, None);
        assert_eq!(renamed.command.operation.as_deref(), Some("apply"), "whatever it calls itself");
        assert_eq!(script.selects, None, "macOS shows no environment of its own programs");

        computer.refuse_list(true);
        assert_eq!(super::running(&system), None);
    }

    #[test]
    fn a_disk_that_doesnt_answer_holds_nobody_up() {
        let (computer, system) = computer(Os::Linux);
        computer.add(Program::new(10, 1, "terraform").words("terraform apply").folder("/work"));
        computer.hold_folders(true);
        assert_eq!(running(&system).unwrap().own[0].folder, None);
        // Nor is it left to more than one thread, however often somebody looks.
        assert_eq!(running(&system).unwrap().own[0].folder, None);
        assert_eq!(computer.asked("asked for a folder"), 1);
        computer.hold_folders(false);
        let is_told =
            || running(&system).unwrap().own[0].folder.as_deref() == Some("/work".as_ref());
        while !is_told() {}
    }
}
