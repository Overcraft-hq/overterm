//! The follower over any source: what it asks for, what it keeps once, and
//! when it follows again.

use std::sync::Mutex;

use futures::executor::block_on;
use futures::future::{BoxFuture, FutureExt};
use futures::stream::{self, BoxStream, StreamExt};
use overterm_logs::{FollowEvent, FollowState, LogFeed, LogLine, LogSource, follow};

/// Each `follow` hands out the next list of batches as a stream that ends;
/// `again` says how many ends are followed again.
struct FakeSource {
    batches: Mutex<Vec<Vec<Vec<LogLine>>>>,
    again: Mutex<usize>,
    asked: Mutex<Vec<(usize, Option<String>)>>,
    resumes: bool,
    /// The stream stays open after its batches.
    stays_open: bool,
}

impl FakeSource {
    fn new(batches: Vec<Vec<Vec<LogLine>>>, again: usize) -> FakeSource {
        FakeSource {
            batches: Mutex::new(batches),
            again: Mutex::new(again),
            asked: Mutex::default(),
            resumes: false,
            stays_open: false,
        }
    }
}

impl LogSource for FakeSource {
    fn follow(
        &self,
        tail: usize,
        after: Option<String>,
    ) -> BoxFuture<'_, Option<BoxStream<'static, Vec<LogLine>>>> {
        self.asked.lock().expect("asked").push((tail, after));
        let mut batches = self.batches.lock().expect("batches");
        let next = if batches.is_empty() { None } else { Some(batches.remove(0)) };
        let open = self.stays_open;
        async move {
            next.map(|batches| {
                let batches = stream::iter(batches);
                if open { batches.chain(stream::pending()).boxed() } else { batches.boxed() }
            })
        }
        .boxed()
    }

    fn follows_again(&self) -> BoxFuture<'_, bool> {
        let mut again = self.again.lock().expect("again");
        let answer = *again > 0;
        *again = again.saturating_sub(1);
        async move { answer }.boxed()
    }

    fn resumes_itself(&self) -> bool {
        self.resumes
    }
}

fn line(second: &str, message: &str, source: Option<&str>) -> LogLine {
    LogLine {
        timestamp: Some(format!("2026-10-27T10:00:{second}Z")),
        message: message.to_owned(),
        source: source.map(str::to_owned),
        ..LogLine::default()
    }
}

/// Followed into a feed, merging or not; the events said.
fn run(source: &FakeSource, feed: &mut LogFeed, merging: bool) -> Vec<FollowEvent> {
    let mut events = Vec::new();
    let mut state = FollowState::new();
    block_on(follow(source, 50, &mut state, |event| {
        if let FollowEvent::Lines(lines) = &event {
            let now = std::time::Instant::now();
            feed.take(lines.clone(), merging, now);
            feed.flush(now);
        }
        events.push(event);
    }));
    events
}

fn messages(feed: &LogFeed) -> Vec<String> {
    feed.lines().iter().map(|line| line.message.clone()).collect()
}

/// Followed again from the newest line's time: what that second said again
/// is dropped, nothing shows twice.
#[test]
fn followed_again_from_where_it_stopped() {
    let source = FakeSource::new(
        vec![
            vec![vec![line("01", "one", None), line("02", "two", None)]],
            vec![vec![line("02", "two", None), line("03", "three", None)]],
        ],
        1,
    );
    let mut feed = LogFeed::new();
    let events = run(&source, &mut feed, false);
    assert_eq!(messages(&feed), ["one", "two", "three"]);
    let asked = source.asked.lock().expect("asked").clone();
    assert_eq!(asked, [(50, None), (50, Some("2026-10-27T10:00:02Z".to_owned()))]);
    assert_eq!(events.first(), Some(&FollowEvent::Following(true)));
    assert_eq!(
        events.last(),
        Some(&FollowEvent::Following(false)),
        "ended, and not followed again"
    );
}

/// A line of that time already shown is dropped, one of the same time
/// saying something else is kept, and past that time nothing is dropped.
#[test]
fn followed_again_keeps_a_line_of_the_same_time_not_shown() {
    let source = FakeSource::new(
        vec![
            vec![vec![line("01", "one", None), line("02", "two", None)]],
            vec![vec![
                line("01", "one", None),
                line("02", "two", None),
                line("02", "two, again", None),
                line("03", "three", None),
                line("03", "three", None),
            ]],
        ],
        1,
    );
    let mut feed = LogFeed::new();
    run(&source, &mut feed, false);
    assert_eq!(messages(&feed), ["one", "two", "two, again", "three", "three"]);
}

/// A source that keeps its own place drops nothing by time.
#[test]
fn a_source_that_resumes_itself_drops_nothing() {
    let mut source = FakeSource::new(
        vec![
            vec![vec![line("02", "two", None)]],
            vec![vec![line("01", "one, another partition", None)]],
        ],
        1,
    );
    source.resumes = true;
    let mut feed = LogFeed::new();
    run(&source, &mut feed, false);
    assert_eq!(messages(&feed), ["two", "one, another partition"]);
}

/// Two followers into one feed, merged by time with each other.
#[test]
fn merging_followers_interleave_by_time() {
    let mut feed = LogFeed::new();
    let web = FakeSource::new(
        vec![vec![vec![line("01", "web1", Some("web")), line("04", "web4", Some("web"))]]],
        0,
    );
    let db = FakeSource::new(
        vec![vec![vec![line("02", "db2", Some("db")), line("03", "db3", Some("db"))]]],
        0,
    );
    run(&web, &mut feed, true);
    run(&db, &mut feed, true);
    assert_eq!(messages(&feed), ["web1", "db2", "db3", "web4"]);
}

/// Nothing to follow: it never says it follows.
#[test]
fn nothing_to_follow_says_nothing() {
    let source = FakeSource::new(Vec::new(), 3);
    let mut feed = LogFeed::new();
    assert!(run(&source, &mut feed, false).is_empty());
}

/// Stopped is dropping it: it never says the stream ended, nor is the log
/// followed again.
#[test]
fn stopped_reads_no_more() {
    let mut source = FakeSource::new(vec![vec![vec![line("01", "one", None)]]], 1);
    source.stays_open = true;
    let mut state = FollowState::new();
    let mut seen = Vec::new();
    {
        let mut run = Box::pin(follow(&source, 10, &mut state, |event| seen.push(event)));
        assert!((&mut run).now_or_never().is_none(), "still following");
    }
    assert_eq!(
        seen,
        [FollowEvent::Following(true), FollowEvent::Lines(vec![line("01", "one", None)])]
    );
    assert_eq!(source.asked.lock().expect("asked").len(), 1);
    assert_eq!(*source.again.lock().expect("again"), 1, "never asked to follow again");
}
