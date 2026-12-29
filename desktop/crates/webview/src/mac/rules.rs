//! Content rule lists (Swift's `BrowserShields.load`): compiled once into a
//! store of the app's own folder, by an identifier that carries their pin,
//! and looked up there after.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use futures::channel::oneshot;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};

pub type Lists = Rc<Vec<Retained<WKContentRuleList>>>;

/// Each list's answer at its place, and how many are in.
type Got = Rc<RefCell<(Vec<Option<Retained<WKContentRuleList>>>, usize)>>;

/// Each of `lists` (its name and JSON) compiled, or found compiled, in a store
/// at `folder`: those that compiled, in order; none when the store can't be
/// made or nothing compiled.
pub fn compile(
    folder: &Path,
    prefix: &str,
    lists: Vec<(String, String)>,
    tell: oneshot::Sender<Option<crate::Rules>>,
) {
    let Some(main) = MainThreadMarker::new() else {
        let _ = tell.send(None);
        return;
    };
    let _ = std::fs::create_dir_all(folder);
    let url =
        NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&folder.to_string_lossy()), true);
    // SAFETY: on the main thread, with a folder's address.
    let Some(store) = (unsafe { WKContentRuleListStore::storeWithURL(Some(&url), main) }) else {
        let _ = tell.send(None);
        return;
    };
    let count = lists.len();
    if count == 0 {
        let _ = tell.send(None);
        return;
    }
    // Each list's answer at its place; told once the last is in.
    let got: Got = Rc::new(RefCell::new((vec![None; count], 0)));
    let tell = Rc::new(RefCell::new(Some(tell)));
    for (at, (name, json)) in lists.into_iter().enumerate() {
        let identifier = NSString::from_str(&format!("{prefix}.{name}"));
        let done = {
            let (got, tell) = (got.clone(), tell.clone());
            Rc::new(move |list: Option<Retained<WKContentRuleList>>| {
                let mut got = got.borrow_mut();
                got.0[at] = list;
                got.1 += 1;
                if got.1 == count {
                    let all: Vec<_> = got.0.iter().flatten().cloned().collect();
                    let answer = (!all.is_empty()).then(|| crate::Rules { lists: Rc::new(all) });
                    if let Some(tell) = tell.borrow_mut().take() {
                        let _ = tell.send(answer);
                    }
                }
            })
        };
        let (store_again, compiled_id, source) =
            (store.clone(), identifier.clone(), NSString::from_str(&json));
        let looked = block2::RcBlock::new(move |found: *mut WKContentRuleList, _: *mut NSError| {
            // SAFETY: WebKit hands a list it retains for the call, or null.
            if let Some(found) = unsafe { Retained::retain(found) } {
                done(Some(found));
                return;
            }
            let done = done.clone();
            let made =
                block2::RcBlock::new(move |made: *mut WKContentRuleList, _: *mut NSError| {
                    // SAFETY: as above.
                    done(unsafe { Retained::retain(made) });
                });
            // SAFETY: on the main thread, where WebKit answers too.
            unsafe {
                store_again
                    .compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                        Some(&compiled_id),
                        Some(&source),
                        Some(&made),
                    );
            }
        });
        // SAFETY: on the main thread, where WebKit answers too.
        unsafe {
            store.lookUpContentRuleListForIdentifier_completionHandler(
                Some(&identifier),
                Some(&looked),
            )
        };
    }
}
