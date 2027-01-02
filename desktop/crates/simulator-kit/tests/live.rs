//! Opt-in: a booted simulator's screen, opened and given back, read only.
//! Off unless `OVERTERM_SIMULATOR_LIVE_UDID` names a device that is already
//! booted — this never boots, erases or changes one, and CI never sets it.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

fn main() {
    let Ok(udid) = std::env::var("OVERTERM_SIMULATOR_LIVE_UDID") else {
        // Without Xcode's folder nothing opens: the column falls back to
        // screenshots, on every system.
        let nowhere = std::env::temp_dir().join("overterm-no-xcode");
        assert!(overterm_simulator_kit::load(&nowhere).is_none());
        println!("live: skipped (OVERTERM_SIMULATOR_LIVE_UDID is not set)");
        return;
    };
    let developer = std::process::Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .output()
        .map(|it| PathBuf::from(String::from_utf8_lossy(&it.stdout).trim()))
        .expect("xcode-select");
    let kit = overterm_simulator_kit::load(&developer).expect("Xcode's frameworks open");
    println!("live: CoreSimulator {:?}", kit.version());
    let device = kit.device(&udid).expect("the device is in the default set");
    if !device.is_booted() {
        println!("live: the device is shut down; boot it first: this test never does");
        return;
    }
    let (tell, drawn) = mpsc::channel::<()>();
    let tell = std::sync::Mutex::new(tell);
    let screen = device
        .screen(Box::new(move || {
            let _ = tell.lock().map(|it| it.send(()));
        }))
        .expect("a display");
    println!("live: {:?} pixels", screen.pixels());
    let _ = drawn.recv_timeout(Duration::from_secs(5));
    let input = device.input();
    println!("live: input {}", if input.is_some() { "reached" } else { "not reached" });
    println!("live: ok, the screen given back as it goes");
}
