//! What a checkpoint of a big checkout takes: `measure <folder> <base>`.
use std::path::Path;
use std::time::Instant;

use jiff::Timestamp;
use overterm_checkpoints::{Checkpoints, Reason, Taken};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Platform};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let platform =
        Platform::isolated(App { id: "overterm.measure", name: "M", folder: "m" }).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let folder = Path::new(&arguments[1]);
    let it = Checkpoints::new(&arguments[2], &processes, &platform.environment()).unwrap();
    let cancel = Cancel::new();
    let time = |what: &str, run: &mut dyn FnMut()| {
        let start = Instant::now();
        run();
        println!("{what}: {:.2} s", start.elapsed().as_secs_f64());
    };
    let take = || it.take(folder, Reason::TurnEnded, None, Timestamp::now(), &cancel).unwrap();
    time("the first", &mut || drop(take()));
    time("nothing changed", &mut || assert!(matches!(take(), Taken::Same(_))));
    for n in 0..12 {
        std::fs::write(folder.join(format!("d{n}/f{n}.txt")), format!("changed {n}")).unwrap();
    }
    time("a turn of twelve files", &mut || drop(take()));
    let first = it.list(folder, &cancel).unwrap().pop().unwrap();
    let mut question = None;
    time("the question", &mut || question = Some(it.question(folder, &first, &cancel).unwrap()));
    let question = question.unwrap();
    time("the restore", &mut || {
        let done = it.restore(&question, &Default::default(), &[], Timestamp::now(), &cancel);
        assert_eq!(done.unwrap().written.len(), 12);
    });
}
