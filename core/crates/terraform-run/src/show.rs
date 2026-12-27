//! What is in a plan. Terraform reads its own file: nobody else knows how, and it asks the
//! providers what their values mean.

use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::time::Duration;

use overterm_platform::process::{Command, Exit, Finished, Keep, Run, Signal, Stopped};
use overterm_platform::sealed::SealedError;
use overterm_terraform::agent::ForAgent;
use overterm_terraform::hidden::Hidden;
use overterm_terraform::plan::Plan;

use crate::environment::Purpose;
use crate::long::Out as _;
use crate::plan_file::SealedPlan;
use crate::run::{Error, Terraform, failed};

/// Before the plan's name. What it says has every secret in the clear.
const SHOW: [&str; 3] = ["show", "-json", "-no-color"];

const TIME: Duration = Duration::from_secs(300);
const GRACE: Duration = Duration::from_secs(2);
const MOST_JSON: usize = 64 << 20;
/// A file that an agent names may be anything.
const MOST_SAVED: u64 = 64 << 20;

/// Why a plan isn't shown.
#[derive(Debug)]
pub enum NotShown {
    /// The plan's file.
    File(SealedError),
    /// It isn't one that `terraform plan -out` has written.
    NoPlan,
    TooLarge,
    Error(Error),
}

impl fmt::Display for NotShown {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::File(error) => write!(out, "the plan's file can't be read: {error}"),
            Self::NoPlan => {
                out.write_str("that is no saved plan: terraform plan -out=FILE writes one")
            }
            Self::TooLarge => write!(out, "the file is larger than {} MB", MOST_SAVED >> 20),
            Self::Error(Error::TooMuch(_)) => {
                write!(out, "what is in the plan is more than {} MB", MOST_JSON >> 20)
            }
            Self::Error(error) => write!(out, "{error}"),
        }
    }
}

impl std::error::Error for NotShown {}

impl From<Error> for NotShown {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

impl From<io::Error> for NotShown {
    fn from(error: io::Error) -> Self {
        Self::File(error.into())
    }
}

impl Terraform {
    /// What is in `plan`, which was made in this folder, masked as it is read; and what has
    /// to be masked while it is applied. The providers have the person's variables, as they
    /// had when they planned.
    pub async fn show(&self, plan: &SealedPlan) -> Result<(Plan, Hidden), NotShown> {
        self.show_with(plan, Purpose::Reaching).await
    }

    /// The same of a file that an agent has saved, without a credential. **It starts the
    /// providers of the checkout**, as [`ContentsForAgent::values`] does and under the same
    /// condition.
    ///
    /// [`ContentsForAgent::values`]: crate::ContentsForAgent::values
    pub async fn show_for_agent(&self, saved: File) -> Result<ForAgent<Plan>, NotShown> {
        /// Of a zip.
        const BEGINNING: [u8; 4] = *b"PK\x03\x04";
        // A copy: nobody writes to it once it was looked at, and theirs stays where it is.
        let copy = self.runs().plan_file()?;
        let mut bytes = Vec::new();
        saved.take(MOST_SAVED + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MOST_SAVED {
            return Err(NotShown::TooLarge);
        }
        if !bytes.starts_with(&BEGINNING) {
            return Err(NotShown::NoPlan);
        }
        File::options().write(true).create_new(true).open(copy.path())?.write_all(&bytes)?;
        let (plan, _) = self.show_with(&copy.take()?, Purpose::Reading).await?;
        Ok(plan.for_agent())
    }

    async fn show_with(
        &self,
        plan: &SealedPlan,
        purpose: Purpose,
    ) -> Result<(Plan, Hidden), NotShown> {
        const NAME: &str = "terraform show";
        self.runs().scratch.make().map_err(Error::Scratch)?;
        let lent = plan.plan().lend(plan.folder()).map_err(NotShown::File)?;
        let mut arguments: Vec<OsString> = SHOW.map(Into::into).into();
        arguments.push(lent.name().to_owned());
        let environment = self.environment(purpose, None, self.folder());
        let command = Command::new(self.program(), environment)
            .args(arguments)
            .directory(self.folder())
            .reading(lent);
        let time = self.time(TIME);
        let run = Run::new(command)
            .timeout(Some(time))
            .stopped_by(Signal::Interrupt, GRACE)
            .keep_stdout(Keep::First(MOST_JSON));
        let ended: Finished = self.runs().long.run(run).await.map_err(Error::Start)?;
        Err(match (ended.stopped, ended.exit) {
            (Some(Stopped::TimedOut), _) => Error::TimedOut(NAME, time),
            (Some(_), _) => Error::Stopped,
            _ if ended.stdout_cut => Error::TooMuch(NAME),
            (None, Exit::Code(0)) => match Plan::read_with_hidden(&ended.stdout) {
                Ok(read) => return Ok(read),
                Err(error) => Error::Answer(NAME, error),
            },
            _ => failed(NAME, &ended),
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_there_is() {
        assert_eq!(SHOW.join(" "), "show -json -no-color");
    }
}
