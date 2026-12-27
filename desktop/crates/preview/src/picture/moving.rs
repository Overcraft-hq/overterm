//! A picture that moves: its frames are made as they are needed, on a thread
//! of their own, so that a long one takes no more memory than a short one.

use std::sync::mpsc::{Receiver, sync_channel};

use super::decode::{Frame, Moves};

/// So many frames wait to be shown.
const AHEAD: usize = 2;

/// From the first frame on, as often as the file says. The thread ends when
/// nobody takes them any more.
pub(super) fn play(moves: Moves) -> Receiver<Frame> {
    let (give, frames) = sync_channel(AHEAD);
    let work = move || {
        let mut round = 0;
        loop {
            let Some((frames, times)) = moves.frames() else { return };
            let mut has_shown = false;
            for frame in frames {
                // Damaged from here on: what came before is shown again.
                let Ok(frame) = frame else { break };
                has_shown = true;
                if give.send(frame).is_err() {
                    return;
                }
            }
            round += 1;
            if !has_shown || times.is_some_and(|times| round >= times) {
                return;
            }
        }
    };
    // Without a thread nothing comes: the first picture stays.
    let _ = std::thread::Builder::new().name("moving picture".to_owned()).spawn(work);
    frames
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::decode::tests::blinking;
    use super::super::{Coding, decode};
    use super::*;

    #[test]
    fn it_goes_round_and_holds_only_a_few() {
        let moves = decode(blinking(3, 20), Coding::Gif).unwrap().moves.unwrap();
        let frames = play(moves);
        let first = |frame: Frame| frame.pixels.levels[0].rgba[0][0];
        let seen: Vec<u8> =
            (0..7).map(|_| first(frames.recv_timeout(Duration::from_secs(20)).unwrap())).collect();
        assert_eq!(seen, [255, 0, 255, 255, 0, 255, 255]);
    }
}
