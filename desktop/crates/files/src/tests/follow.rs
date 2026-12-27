use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use overterm_platform::watch::Watchers;

use crate::follow::{Follower, News, Read, Way};

fn told(news: &mut UnboundedReceiver<News>, folder: &Path) -> bool {
    while let Ok(told) = news.try_recv() {
        if matches!(&told, News::Changed(folders) if folders.iter().any(|it| it == folder)) {
            return true;
        }
    }
    false
}

fn until(news: &mut UnboundedReceiver<News>, folder: &Path) {
    let begun = Instant::now();
    while !told(news, folder) {
        assert!(begun.elapsed().as_secs() < 20, "nothing was told of {}", folder.display());
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Both ways, on every system: which one is taken is another question.
#[test]
fn a_folder_is_told_of_when_something_comes_or_goes() {
    for way in [Way::Whole, Way::OnlyOpen] {
        let folder = tempfile::tempdir().unwrap();
        // By another name than the real one, where there is another.
        let top = folder.path().to_owned();
        for name in ["open/inner", "closed/inner"] {
            fs::create_dir_all(top.join(name)).unwrap();
        }
        fs::write(top.join("open/file"), "").unwrap();
        let read = Read::default();
        let open: Vec<PathBuf> = vec![top.clone(), top.join("open")];
        let real: HashSet<PathBuf> = open.iter().filter_map(|it| read.add(it)).collect();
        assert_eq!(real.len(), 2);
        let (tell, mut news) = unbounded();
        let watchers = Watchers::default();
        let following = Follower::start(way, &top, real, read, &watchers, tell).unwrap();
        // FSEvents tells of what was a moment before, too.
        std::thread::sleep(Duration::from_millis(400));
        told(&mut news, Path::new("none"));

        fs::write(top.join("open/new"), "").unwrap();
        until(&mut news, &top.join("open"));
        fs::create_dir(top.join("folder")).unwrap();
        until(&mut news, &top);
        fs::rename(top.join("open/inner"), top.join("open/other")).unwrap();
        until(&mut news, &top.join("open"));
        // What is written in a file, or happens in a closed folder, is
        // nothing: the end of it comes after it.
        std::thread::sleep(Duration::from_millis(400));
        told(&mut news, Path::new("none"));
        fs::write(top.join("closed/inner/new"), "").unwrap();
        fs::write(top.join("closed/new"), "").unwrap();
        fs::write(top.join("end"), "").unwrap();
        let begun = Instant::now();
        let mut all = Vec::new();
        while !all.iter().any(|it| matches!(it, News::Changed(it) if it.contains(&top))) {
            assert!(begun.elapsed().as_secs() < 20, "{way:?}: {all:?}");
            all.extend(news.try_recv());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(all.iter().all(|it| *it == News::Changed(vec![top.clone()])), "{way:?}: {all:?}");
        drop(following);
    }
}

#[test]
fn a_persons_own_folder_is_not_followed_whole() {
    let way = |root: &str| Way::of(Path::new(root), Some(Path::new("/home/me")));
    for root in ["/home/me", "/home", "/"] {
        assert_eq!(way(root), Way::OnlyOpen, "{root}");
    }
    let whole = if cfg!(target_os = "linux") { Way::OnlyOpen } else { Way::Whole };
    assert_eq!(way("/home/me/code/shop"), whole);
}

#[test]
fn a_folder_that_isnt_there_cant_be_followed() {
    let folder = tempfile::tempdir().unwrap();
    let nowhere = folder.path().join("nowhere");
    let (tell, _news) = unbounded();
    for way in [Way::Whole, Way::OnlyOpen] {
        let (read, watchers) = (Read::default(), Watchers::default());
        let started = Follower::start(way, &nowhere, HashSet::new(), read, &watchers, tell.clone());
        assert!(started.is_err(), "{way:?}");
    }
}
