//! A child of the test's own: the only real process that a test changes.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::process::Process;
use crate::signal::Aim;
use crate::system::System;

/// Ends with the test, whatever came of it.
pub struct Own(pub Child);

impl Drop for Own {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Own {
    pub fn start(program: &mut Command) -> Self {
        Self(program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap())
    }

    /// Waits for `most` bytes of what it says.
    pub fn says(&mut self, most: usize) -> String {
        let mut said = vec![0; most];
        self.0.stdout.as_mut().unwrap().read_exact(&mut said).unwrap();
        String::from_utf8(said).unwrap()
    }

    #[cfg(unix)]
    pub fn tell(&mut self, line: &str) {
        let input = self.0.stdin.as_mut().unwrap();
        std::io::Write::write_all(input, line.as_bytes()).unwrap();
    }

    pub fn process(&self, system: &dyn System) -> Process {
        system.process(self.0.id()).unwrap()
    }

    pub fn aim(&self, system: &dyn System) -> Aim {
        #[cfg(target_os = "linux")]
        assert!(eventually(|| self.has_begun()), "it began");
        let id = self.process(system).id;
        Aim::new(id, system.identity(id).path)
    }

    /// Whether it runs its own program, and waits in it. Linux lets the test go on a
    /// moment before: until then the child is seen with the test's program.
    #[cfg(target_os = "linux")]
    fn has_begun(&self) -> bool {
        let of = |who: &str| std::fs::read_link(format!("/proc/{who}/exe")).unwrap();
        let id = self.0.id().to_string();
        let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).unwrap();
        of(&id) != of("self") && stat.rsplit(')').next().is_some_and(|it| it.starts_with(" S"))
    }
}

pub fn eventually(is: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if is() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    is()
}
