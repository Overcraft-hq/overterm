use std::collections::HashMap;
use std::hash::Hash;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// What is being asked now, with those who wait for each answer.
type Asked<K, V> = HashMap<K, Vec<Sender<(K, V)>>>;

/// Questions to a disk that may not answer: one that is mounted from a computer that is gone
/// can take minutes, and nothing gets a thread back out of such a read.
///
/// Each is asked on a thread of its own, which is waited for only so long. **One that is
/// still being asked isn't asked a second time**: whoever wants to know the same meanwhile
/// waits for that thread's answer too. So however often it is asked, there is one thread for
/// each thing that doesn't answer.
///
/// Clones know of the same questions.
pub struct Unanswered<K, V>(Arc<Mutex<Asked<K, V>>>);

impl<K, V> Clone for Unanswered<K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K, V> Default for Unanswered<K, V> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<K, V> Unanswered<K, V> {
    fn asked(&self) -> MutexGuard<'_, Asked<K, V>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<K, V> Unanswered<K, V>
where
    K: Clone + Eq + Hash + Send + 'static,
    V: Clone + Send + 'static,
{
    /// The answers that came in time. `longest` is for all of them together.
    ///
    /// This waits: not for the interface's thread.
    pub fn ask(
        &self,
        keys: impl IntoIterator<Item = K>,
        longest: Duration,
        reads: impl Fn(&K) -> V + Clone + Send + 'static,
    ) -> HashMap<K, V> {
        let until = Instant::now() + longest;
        let (tell, told) = channel();
        for key in keys {
            let is_new = {
                let mut asked = self.asked();
                let waiting = asked.entry(key.clone()).or_default();
                waiting.push(tell.clone());
                waiting.len() == 1
            };
            if is_new {
                let mut asking = Asking { asked: self.clone(), key, says: None };
                let reads = reads.clone();
                let ask = move || asking.says = Some(reads(&asking.key));
                // Without a thread there is no answer, and nothing is being asked either.
                let _ = thread::Builder::new().name("asks the disk".to_owned()).spawn(ask);
            }
        }
        drop(tell);
        take(&told, until)
    }
}

fn take<K: Eq + Hash, V>(told: &Receiver<(K, V)>, until: Instant) -> HashMap<K, V> {
    let mut all = HashMap::new();
    while let Ok((key, value)) = told.recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        all.insert(key, value);
    }
    all
}

/// While it is there, its key is being asked: a read that panics ends that too.
struct Asking<K: Clone + Eq + Hash, V: Clone> {
    asked: Unanswered<K, V>,
    key: K,
    says: Option<V>,
}

impl<K: Clone + Eq + Hash, V: Clone> Drop for Asking<K, V> {
    fn drop(&mut self) {
        let waiting = self.asked.asked().remove(&self.key);
        let Some(says) = self.says.take() else { return };
        for one in waiting.into_iter().flatten() {
            // Most of them have gone on without it by then.
            let _ = one.send((self.key.clone(), says.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const SHORT: Duration = Duration::from_millis(30);
    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn one_that_doesnt_answer_holds_nobody_up_and_is_asked_once() {
        let asks = Unanswered::<&str, usize>::default();
        let disk = Arc::new(Mutex::new(()));
        let times = Arc::new(AtomicUsize::new(0));
        let reads = {
            let (disk, times) = (disk.clone(), times.clone());
            move |key: &&str| {
                if key.starts_with("dead") {
                    times.fetch_add(1, Ordering::SeqCst);
                    drop(disk.lock());
                }
                key.len()
            }
        };
        let held = disk.lock().unwrap();
        assert_eq!(asks.ask(["well"], LONG, reads.clone()), [("well", 4)].into());
        for _ in 0..5 {
            let said = asks.ask(["dead/one", "dead/one"], SHORT, reads.clone());
            assert!(said.is_empty(), "{said:?}");
        }
        while times.load(Ordering::SeqCst) == 0 {
            thread::yield_now();
        }
        assert_eq!(asks.asked().len(), 1);

        // Whoever waits when it does answer has it, though another asked.
        let waits = {
            let (asks, reads) = (asks.clone(), reads.clone());
            thread::spawn(move || asks.ask(["dead/one"], LONG, reads))
        };
        while asks.asked()["dead/one"].len() < 11 {
            thread::yield_now();
        }
        drop(held);
        assert_eq!(waits.join().unwrap(), [("dead/one", 8)].into());
        assert_eq!(times.load(Ordering::SeqCst), 1);

        // From then on it is asked again.
        assert_eq!(asks.ask(["dead/one"], LONG, reads), [("dead/one", 8)].into());
        assert_eq!(times.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_read_that_fails_is_no_answer_and_leaves_nothing() {
        let asks = Unanswered::<u8, u8>::default();
        let said = asks.ask([1], LONG, |_| panic!("a read that fails"));
        assert!(said.is_empty());
        assert_eq!(asks.ask([1], LONG, |it| *it), [(1, 1)].into());
    }
}
