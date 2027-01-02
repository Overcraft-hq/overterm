//! The home of a terraform that needs nobody's.

use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

/// A home with nothing in it, and settings by which nothing is downloaded: a provider
/// that isn't there is an error, not a request to somebody's registry.
#[derive(Clone, Debug)]
pub(crate) struct Scratch(PathBuf);

const SETTINGS: &str = "\
# Overterm's: no provider is downloaded.
provider_installation {
  direct {
    exclude = [\"*/*/*\"]
  }
}
";

const FETCHING: &str = "\
# Overterm's: each provider is downloaded from its registry, and none is taken from the checkout.
provider_installation {
  direct {}
}
";

impl Scratch {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    pub(crate) fn settings(&self) -> PathBuf {
        self.0.join("terraformrc")
    }

    /// The settings of an init that nobody is asked about.
    pub(crate) fn fetching(&self) -> PathBuf {
        self.0.join("fetching.terraformrc")
    }

    /// Before each run: it lies among what the system may take away at any time.
    pub(crate) fn make(&self) -> io::Result<()> {
        fs::create_dir_all(self.home())?;
        #[cfg(unix)]
        for folder in [&self.0, &self.home()] {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        }
        for (path, text) in [(self.settings(), SETTINGS), (self.fetching(), FETCHING)] {
            if fs::read(&path).is_ok_and(|there| there == text.as_bytes()) {
                continue;
            }
            // Whole at any time: another terraform may be reading it.
            let mut file = tempfile::NamedTempFile::new_in(&self.0)?;
            file.write_all(text.as_bytes())?;
            file.persist(path).map_err(|error| error.error)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_made_again_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let scratch = Scratch::new(folder.path().join("cache").join("terraform"));
        scratch.make().unwrap();
        fs::write(scratch.settings(), "credentials \"acme.example\" {}").unwrap();
        scratch.make().unwrap();
        scratch.make().unwrap();
        assert_eq!(fs::read_to_string(scratch.settings()).unwrap(), SETTINGS);
        assert_eq!(fs::read_dir(scratch.home()).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 3);
        #[cfg(unix)]
        for (path, mode) in [(scratch.home(), 0o700), (scratch.settings(), 0o600)] {
            use std::os::unix::fs::PermissionsExt as _;
            let is = fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(is, mode);
        }
    }
}
