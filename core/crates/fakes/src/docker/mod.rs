//! Docker (#169, #170). The engine is `overterm_docker::fake`, in Docker's own
//! crate; until it holds what the scenarios need, `crate::swift` serves the
//! Swift scenarios' `FakeDockerEngine`. More of Docker's made-up world (a
//! remote engine's ssh host, the CLI's stand-in) goes here.
