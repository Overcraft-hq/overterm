//! What a worktree would leave behind when it goes, besides its processes: containers of
//! its compose projects, others that have a folder of it mounted, the ports that Overterm
//! keeps for it, its Kubernetes namespace. The question lists them, each with a box, and
//! [`Leftovers::steps`] says in which order they go.

use std::path::{Path, PathBuf};

use crate::compare::count;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub name: String,
    pub containers: usize,
    pub running: usize,
}

/// A container of no project that has a folder of the worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loose {
    pub id: String,
    pub name: String,
    pub is_running: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leftovers {
    pub stacks: Vec<Stack>,
    pub containers: Vec<Loose>,
    /// Project folders in it that have ports of their own.
    pub ports: Vec<PathBuf>,
    /// `kind-dev · shop`
    pub binding: Option<String>,
    /// The Docker that the containers were listed on.
    pub engine: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Stacks,
    Volumes,
    Containers,
    Ports,
    Binding,
}

/// One after the other, and none after one that failed: a worktree whose containers couldn't
/// be taken down stays, with the files that say what they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    TakeDown { project: String, with_volumes: bool },
    RemoveContainer(Loose),
    RemoveWorktree,
    ForgetPorts(PathBuf),
    Unbind,
}

impl Leftovers {
    /// A project without a container leaves nothing.
    fn stacks(&self) -> Vec<&Stack> {
        self.stacks.iter().filter(|stack| stack.containers > 0).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.stacks().is_empty()
            && self.containers.is_empty()
            && self.ports.is_empty()
            && self.binding.is_none()
    }

    /// What the question says of them, a line each.
    pub fn lines(&self) -> Vec<String> {
        let stack = |it: &&Stack| {
            let all = count(it.containers, "container");
            let state = match it.running {
                0 => format!("{all}, stopped"),
                running if running == it.containers => format!("{all}, running"),
                running => format!("{running} of {all} running"),
            };
            format!("• Compose project “{}” — {state}", it.name)
        };
        let loose = |it: &Loose| {
            let state = if it.is_running { "running" } else { "stopped" };
            format!("• Container “{}” — {state}, mounting a folder in it", it.name)
        };
        let mut lines: Vec<String> = self.stacks().iter().map(stack).collect();
        lines.extend(self.containers.iter().map(loose));
        if !self.ports.is_empty() {
            lines.push(
                "• Ports of its own (Up on Free Ports), kept in Overterm’s folder".to_owned(),
            );
        }
        lines.extend(self.binding.iter().map(|it| format!("• Kubernetes binding — {it}")));
        lines
    }

    /// Why Clean Up Merged leaves the worktree where it is: it asks once for many, and
    /// containers aren't taken down with that.
    pub fn keeps(&self) -> Option<String> {
        let stacks = self.stacks();
        let is_up = stacks.iter().any(|it| it.running > 0);
        match (stacks.as_slice(), self.containers.as_slice()) {
            ([], []) => None,
            ([], [one]) => Some(format!("its container “{}” mounts a folder in it", one.name)),
            ([], many) => Some(format!("{} containers mount folders in it", many.len())),
            ([one], _) => {
                let state = if is_up { "is up" } else { "has stopped containers" };
                Some(format!("its stack “{}” {state}", one.name))
            }
            (many, _) => {
                let state = if is_up { "are up" } else { "have stopped containers" };
                Some(format!("its {} compose projects {state}", many.len()))
            }
        }
    }

    /// The question's boxes, and which are ticked at first: all but the one for data.
    pub fn boxes(&self) -> Vec<(Part, String, bool)> {
        let mut boxes = Vec::new();
        let stacks = self.stacks();
        if !stacks.is_empty() {
            let which = match stacks.len() {
                1 => "stack".to_owned(),
                many => format!("{many} stacks"),
            };
            let title = format!("Also bring its {which} down (docker compose down)");
            boxes.push((Part::Stacks, title, true));
            boxes.push((Part::Volumes, "…and remove its volumes too".to_owned(), false));
        }
        if let [first, others @ ..] = self.containers.as_slice() {
            let title = if others.is_empty() {
                format!("Also remove the container “{}” mounting it (docker rm -f)", first.name)
            } else {
                let many = self.containers.len();
                format!("Also remove the {many} containers mounting it (docker rm -f)")
            };
            boxes.push((Part::Containers, title, true));
        }
        if !self.ports.is_empty() {
            boxes.push((Part::Ports, "Forget its ports of its own".to_owned(), true));
        }
        if let Some(binding) = &self.binding {
            let title = format!("Remove its Kubernetes binding ({binding})");
            boxes.push((Part::Binding, title, true));
        }
        boxes
    }

    /// What is done for the boxes that are ticked. Overterm's own notes go last, when the
    /// worktree is gone.
    pub fn steps(&self, ticked: &[Part]) -> Vec<Step> {
        let is = |it: Part| ticked.contains(&it);
        let mut steps = Vec::new();
        if is(Part::Stacks) {
            let with_volumes = is(Part::Volumes);
            let down = |it: &Stack| Step::TakeDown { project: it.name.clone(), with_volumes };
            steps.extend(self.stacks().into_iter().map(down));
        }
        if is(Part::Containers) {
            steps.extend(self.containers.iter().cloned().map(Step::RemoveContainer));
        }
        steps.push(Step::RemoveWorktree);
        if is(Part::Ports) {
            steps.extend(self.ports.iter().cloned().map(Step::ForgetPorts));
        }
        if is(Part::Binding) && self.binding.is_some() {
            steps.push(Step::Unbind);
        }
        steps
    }

    /// Why containers can't go now, asked just before the first step: `now` is the Docker
    /// that Overterm speaks to by then, and `asks` whether it wants a question of its own
    /// (it is production, or read-only), which wasn't asked.
    pub fn refusal(&self, steps: &[Step], now: Option<&str>, asks: bool) -> Option<&'static str> {
        if !steps.iter().any(|step| matches!(step, Step::RemoveContainer(_))) {
            return None;
        }
        if self.engine.is_none() || self.engine.as_deref() != now {
            return Some(
                "Docker is connected to another engine than the one its containers were listed \
                 on. Nothing was removed.",
            );
        }
        asks.then_some(
            "Its engine now asks before removing containers (production or read-only). Nothing \
             was removed; remove them on Docker’s page.",
        )
    }
}

/// Whether a folder that a container has mounted is in the worktree. Docker Desktop has the
/// computer's folders under `/host_mnt`. `worktrees` is the one, as it is called and as it
/// is without links.
pub fn is_mounted(source: &str, worktrees: &[&Path]) -> bool {
    let source = source.strip_prefix("/host_mnt").unwrap_or(source);
    worktrees.iter().any(|worktree| Path::new(source).starts_with(worktree))
}

/// A worktree that Clean Up Merged keeps for what runs in it, and whether it can offer to
/// stop that.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub name: String,
    /// Each process, as it is said.
    pub processes: Vec<String>,
    /// How many of them may be stopped.
    pub stoppable: usize,
    /// Whether that is all of them.
    pub is_whole: bool,
    /// Something in it isn't committed.
    pub is_dirty: bool,
}

impl Held {
    /// Why it stays. `None`: Stop These and Remove is offered.
    pub fn stays(&self) -> Option<&'static str> {
        if !self.is_whole {
            Some("the listing may be incomplete — it stays")
        } else if self.is_dirty {
            Some("it has uncommitted changes — it stays")
        } else if self.processes.is_empty() || self.stoppable < self.processes.len() {
            Some("not every one can be stopped here — it stays")
        } else {
            None
        }
    }

    pub fn lines(&self) -> Vec<String> {
        const MOST: usize = 5;
        let how = if self.processes.len() == 1 { "runs" } else { "run" };
        let many = match self.processes.len() {
            1 => "1 process".to_owned(),
            many => format!("{many} processes"),
        };
        let mut lines = vec![format!("• {} — {many} {how} in it:", self.name)];
        lines.extend(self.processes.iter().take(MOST).map(|it| format!("    {it}")));
        if let more @ 1.. = self.processes.len().saturating_sub(MOST) {
            lines.push(format!("    …and {more} more"));
        }
        lines.extend(self.stays().map(|why| format!("    ({why})")));
        lines
    }

    /// The box for those that can go.
    pub fn title(offered: &[Self]) -> String {
        let which = match offered {
            [one] => format!("“{}”", one.name),
            many => format!("{} kept worktrees", many.len()),
        };
        let what = match offered.iter().map(|it| it.processes.len()).sum::<usize>() {
            1 => "its process".to_owned(),
            many => format!("their {many} processes"),
        };
        format!("Also stop {what} and remove {which}…")
    }
}
