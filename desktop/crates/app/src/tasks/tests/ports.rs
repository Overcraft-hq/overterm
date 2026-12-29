//! The ports of a new worktree: its panes have them from the start, and they are free again
//! once it is gone.

use overterm_tasks::ports::{Block, Ports, RANGE};
use overterm_tasks::setup::Setup;
use overterm_tasks_view::{Does, Source};

use super::*;

/// Writes what its shell was given into `ready`.
const WRITES: &str = if cfg!(windows) {
    "cmd /c \"echo %PORT% %API_PORT% %OVERTERM_PORT_RANGE%> ready\""
} else {
    "echo $PORT $API_PORT $OVERTERM_PORT_RANGE > ready"
};

impl Rig {
    /// From now on the repository's worktrees get ports, as the sheet keeps it.
    fn gives_ports(&self, command: &str) -> PathBuf {
        let launch = &self.editing.launch;
        let git = Git::new(&launch.processes, &launch.platform.environment()).unwrap();
        let (repository, _) = main_checkout(&git, &self.shop).unwrap();
        let ports = Ports { is_on: true, size: 5, variables: vec!["API_PORT".into()] };
        let setup = Setup { command: command.into(), ports, ..Setup::default() };
        launch.platform.folders().make(Folder::Support).unwrap();
        self.editing.began.files(|it| it.setups.set(&repository, &setup)).unwrap();
        repository
    }

    fn blocks(&self) -> Vec<Block> {
        self.editing.began.reserved.now().to_vec()
    }

    fn does_it(&self, what: Does, cx: &mut TestAppContext) {
        let shown = Shown(self.editing.clone());
        self.window.update(cx, |it, window, cx| shown.does(what, it, window, cx)).unwrap();
    }
}

fn agrees(answer: &str, cx: &mut TestAppContext) {
    until(cx, "a question", |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer(answer);
}

#[gpui::test]
fn a_new_worktrees_panes_have_its_ports(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.gives_ports(WRITES);
    rig.asks_for("feat/cart", "", "Fix the cart", cx);
    let worktree = rig.home.join("shop-wt-feat-cart");
    until(cx, "the setup has run", |_| {
        std::fs::read_to_string(worktree.join("ready")).is_ok_and(|it| it.ends_with('\n'))
    });
    let [block] = &rig.blocks()[..] else { panic!("{:?}", rig.blocks()) };
    let (first, last) = (*block.ports.start(), *block.ports.end());
    assert!(RANGE.contains(&first) && RANGE.contains(&last) && last == first + 4);
    let given = std::fs::read_to_string(worktree.join("ready")).unwrap();
    assert_eq!(given.trim(), format!("{first} {} {first}-{last}", first + 1));
    assert_eq!(block.name, "feat/cart");

    // Whatever starts in it later has them too, and nothing elsewhere does.
    let reserved = &rig.editing.began.reserved;
    assert_eq!(reserved.environment(Some(&block.worktree.join("src"))), block.environment());
    assert!(reserved.environment(Some(&rig.shop)).is_empty());
    assert!(reserved.environment(None).is_empty());
    // The next run of the app reads them before its first pane.
    let again = Reserved::open(&rig.editing.launch.platform);
    assert_eq!(*again.now(), *rig.blocks());
    assert_eq!(reserved.for_agents()[0].first, first);
    let said = reserved.summary().unwrap();
    assert!(said.ends_with(&format!("{first}–{last} feat/cart.")), "{said}");
}

#[gpui::test]
fn a_worktree_that_goes_gives_its_ports_back(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    git(&rig.shop, &["config", "user.name", "Somebody"]);
    git(&rig.shop, &["config", "user.email", "somebody@example.test"]);
    let repository = rig.gives_ports("");
    let sampler = cx.update(|cx| rig.editing.panes.read(cx).readings().read(cx).sampler().clone());
    let ports = rig.editing.began.files(|it| it.setups.of(&repository)).ports;
    let reserve = |worktree: &Path, name: &str| {
        let reserved = &rig.editing.began.reserved;
        assert_eq!(reserved.reserve(worktree, &repository, name, &ports, &sampler), None);
    };
    let (cart, tax) = (rig.begun("cart"), rig.begun("tax"));
    reserve(&cart, "feat/cart");
    reserve(&tax, "feat/tax");
    assert_eq!(rig.blocks().len(), 2);

    rig.does_it(Does::Remove(tax.clone()), cx);
    agrees("Remove", cx);
    until(cx, "its ports are free", |_| rig.blocks().len() == 1);
    assert!(!tax.exists());
    assert_eq!(rig.blocks()[0].worktree, cart);

    rig.does_it(Does::Archive(cart.clone()), cx);
    agrees("Archive", cx);
    until(cx, "its ports are free too", |_| rig.blocks().is_empty());
    let mut task = rig.editing.began.all().into_iter().find(|it| it.is_archived()).unwrap();
    // Whoever takes it up again has ports from the start.
    task.repository = repository.clone();
    rig.does_it(Does::Restore(Box::new(task)), cx);
    until(cx, "it has ports again", |_| rig.blocks().len() == 1);
    assert_eq!(rig.blocks()[0].worktree, cart);
    rig.question(cx);

    // Somebody deletes one elsewhere: its ports go as the board is read.
    rig.answers(1, cx);
    reserve(&tax, "feat/tax");
    rig.editing.began.reserved.forget_deleted().unwrap();
    assert_eq!(rig.blocks().len(), 1);
}
