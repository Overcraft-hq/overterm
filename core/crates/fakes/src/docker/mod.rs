//! Docker (#169, #170). The engine is `overterm_docker::fake`, in Docker's own
//! crate; [`engine`] starts it where an isolated run reaches it, for a
//! scenario to hand the app (`OVERTERM_DOCKER_HOST`). More of Docker's made-up
//! world (a remote engine's ssh host, the CLI's stand-in) goes here.

use std::io;

use overterm_platform::Platform;

pub use overterm_docker::fake::{FakeContainer, FakeEngine, FakeImage, Recorded};

/// The socket's name in the run's runtime folder.
pub const SOCKET: &str = "docker.sock";

/// The engine for an isolated run, serving `containers` and holding `/events`
/// open as a real one does: on a socket in the run's own runtime folder where
/// the system has them, else on the loopback. Refused for the person's run.
/// [`FakeEngine::host`] says where, as `OVERTERM_DOCKER_HOST` spells it.
pub fn engine(platform: &Platform, containers: Vec<FakeContainer>) -> io::Result<FakeEngine> {
    #[cfg(unix)]
    let engine = FakeEngine::unix(&crate::place::socket_path(platform, SOCKET)?, containers)?;
    #[cfg(not(unix))]
    let engine = {
        if !platform.is_isolated() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "a fake serves only an isolated run",
            ));
        }
        FakeEngine::tcp(containers)?
    };
    engine.hold_events();
    Ok(engine)
}
