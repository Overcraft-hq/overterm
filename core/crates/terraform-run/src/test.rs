//! A folder's tests. They make real things where a provider isn't mocked, so nothing runs
//! that nobody has agreed to.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::path::MAIN_SEPARATOR_STR;

use overterm_platform::process::{Command, Exit};
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::stream::Status;
use overterm_terraform::testing::Reach;

use crate::ask::TEST;
use crate::ending::Holds;
use crate::environment::Purpose;
use crate::heard::Told;
use crate::long::{Going, Ready, Work, is_hcp, sealed};
use crate::run::{Refused, Terraform};
use crate::turns::{Does, Who};

/// It leaves nothing, if all goes well ([`Told::left`]).
#[derive(Debug)]
pub struct Test(());

impl sealed::Sealed for Test {}

impl Work for Test {
    type Done = ();
    const DOES: Does = Does::Test;

    /// Every one of them passed. An end that says otherwise counts for more than the exit
    /// code.
    fn done(self, exit: Exit, told: &Told) -> Option<io::Result<()>> {
        let has_failed = told.tests.as_ref().is_some_and(|tally| tally.status != Status::Pass);
        (exit.succeeded() && !has_failed).then_some(Ok(()))
    }
}

impl Terraform {
    /// Runs the tests of `root`, which is what this folder of `checkout`'s says now, or
    /// those of one file, by its path as [`Checkout::tests`] has it.
    ///
    /// `agreed` is what somebody was shown that they reach, and said yes to. It is read
    /// again here, and where there is more of it than that, nothing runs. So with nothing
    /// agreed to, as for an agent, only tests run that look at the code; these have no
    /// credential either.
    ///
    /// Nor do they run beside others of the folder, or an init, which changes what they
    /// use: these are named instead of waited for, since what they reach may be other than
    /// it was by then.
    pub async fn test(
        &self,
        root: &Root,
        checkout: &Checkout,
        only: Option<&str>,
        agreed: &BTreeSet<Reach>,
    ) -> Result<Going<Test>, Refused> {
        if root.backend().as_ref().is_some_and(is_hcp) {
            return Err(Refused::TestsElsewhere);
        }
        self.reads(root)?;
        let who = Who { does: Does::Test, folder: self.folder().to_owned() };
        let place = self.runs().turns.line_up(vec![self.own()], who);
        if let Some(who) = place.behind() {
            return Err(Refused::Busy(who));
        }
        let tests = checkout.tests(self.folder(), only).filter(|tests| !tests.files.is_empty());
        let reaches = tests.ok_or(Refused::NoTests)?.reaches();
        if !reaches.is_subset(agreed) {
            return Err(Refused::Reaches(&reaches - agreed));
        }
        let purpose = if reaches.is_empty() { Purpose::Reading } else { Purpose::Reaching };
        self.runs().scratch.make().map_err(Refused::Scratch)?;
        let mut arguments: Vec<OsString> = TEST.map(Into::into).into();
        // As terraform finds it, or it isn't found.
        arguments.extend(
            only.map(|path| format!("-filter={}", path.replace('/', MAIN_SEPARATOR_STR)).into()),
        );
        let environment = self.environment(purpose, None, self.folder());
        let command =
            Command::new(self.program(), environment).args(arguments).directory(self.folder());
        // Mocked, it has made nothing that anybody would miss.
        let holds = if reaches.is_empty() { Holds::Nothing } else { Holds::Things };
        let runner = self.runs().long.clone();
        Ok(Ready { runner, command, holds, work: Test(()), place }.start())
    }
}
