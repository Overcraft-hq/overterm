//! Does macOS ask when this program reads a password that another one saved?
//!
//! A preview in Rust beside the Swift app would read the Swift app's
//! passwords. Whether each read shows a question, and whether "Always Allow"
//! lasts, can only be seen by a person: run this by hand. It never prints a
//! password, only whether it was read and how long that took. No test and no
//! script runs it.
//!
//! From the repository's root:
//!
//! 1. Save an item of our own with another program, Apple's `security`:
//!
//!    ```sh
//!    security add-generic-password -s io.github.overcraft-hq.overterm.question \
//!        -a question -w not-a-secret
//!    ```
//!
//! 2. Read it: `cargo run -p overterm-platform --example keychain_question`.
//!    Expected: macOS asks, and wants the login password. Choose **Allow**,
//!    and note what was printed.
//! 3. The same again. Expected: it asks again. Choose **Always Allow**.
//! 4. The same again. Expected: no question, and "read" at once.
//! 5. Build it as another version, as an update is: add a space to a line of
//!    this file that is printed, and run it again. Does it ask? It is
//!    expected to, since a program without a signature is known by its bytes.
//! 6. Sign it with the identity `make install` uses, and repeat 3 to 5,
//!    signing after each build. Expected: "Always Allow" lasts now.
//!
//!    ```sh
//!    codesign --force --sign "$SIGN_IDENTITY" target/debug/examples/keychain_question
//!    target/debug/examples/keychain_question
//!    ```
//!
//! 7. A real one of the Swift app's: in Keychain Access find an item whose
//!    kind of name is "Overterm database password", open it, and give its
//!    "Where" and "Account":
//!    `target/debug/examples/keychain_question '<where>' '<account>'`.
//!    Say **Allow**, not Always, unless it should stay so.
//! 8. Remove the item of step 1:
//!    `security delete-generic-password -s io.github.overcraft-hq.overterm.question`
//!
//! What to write down: for 2 to 7, whether there was a question, whether it
//! wanted the password, and the line printed.

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    use overterm_platform::secrets::SecretName;
    use overterm_platform::{App, Platform};

    let mut arguments = std::env::args().skip(1);
    let name = match (arguments.next(), arguments.next()) {
        (Some(service), Some(account)) => SecretName::new(service, account),
        _ => SecretName::new("io.github.overcraft-hq.overterm.question", "question"),
    };
    let platform = Platform::the_persons(App::OVERTERM)?;
    println!("Reading. If macOS asks, answer it.");
    let started = std::time::Instant::now();
    let answer = match platform.secrets().read(&name) {
        Ok(Some(_)) => "read".to_owned(),
        Ok(None) => "there is none by that name".to_owned(),
        Err(error) => format!("not read: {error}"),
    };
    println!("{answer}, after {:.1} s", started.elapsed().as_secs_f64());
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("only on macOS");
}
