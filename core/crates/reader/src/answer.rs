use std::fs::File;
use std::io;

use crate::ask::Bounds;
use crate::closed::{Open, Way};
use crate::wire::{self, In, Out};
use crate::words::size;
use crate::{closed, memory};

/// All of a reading program: what it is given from standard input, what it
/// answers to standard output, and the end. Its `main` does nothing else.
/// `serve` runs on a thread with room for `stack` bytes, which are only set
/// aside; the two are its own handles, with nothing between them and the
/// pipes.
///
/// `--check <folder>` tries the ways out instead (`check.rs`), and
/// `--check <folder> decoder` those that [`Way::VideoDecoder`] leaves.
pub fn run(stack: usize, serve: impl FnOnce(File, File) -> io::Result<()> + Send + 'static) -> ! {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|argument| argument == "--check") {
        let folder = arguments.next().unwrap_or_default();
        let is_open = arguments.next().is_some_and(|way| way == "decoder");
        let way = if is_open { Way::VideoDecoder } else { Way::None };
        crate::check::run(folder.as_ref(), way);
    }
    let answer = move || {
        let (Ok(input), Ok(output)) = (own(&io::stdin()), own(&io::stdout())) else { return };
        // An app that is gone is no news to anybody.
        let _ = serve(input, output);
    };
    let reading = std::thread::Builder::new().stack_size(stack).spawn(answer);
    let is_well = reading.is_ok_and(|reading| reading.join().is_ok());
    std::process::exit(i32::from(!is_well))
}

#[cfg(unix)]
fn own(stream: &impl std::os::fd::AsFd) -> io::Result<File> {
    Ok(stream.as_fd().try_clone_to_owned()?.into())
}

#[cfg(windows)]
fn own(stream: &impl std::os::windows::io::AsHandle) -> io::Result<File> {
    Ok(stream.as_handle().try_clone_to_owned()?.into())
}

/// What the program may have, as the app says it before the file: bytes, and
/// seconds of the processor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub memory: u64,
    pub seconds: u64,
}

impl Room {
    pub fn write(self, out: &mut Out) -> io::Result<()> {
        out.long(self.memory)?;
        out.long(self.seconds)
    }

    pub fn read(input: &mut In) -> wire::Result<Self> {
        Ok(Self { memory: input.long()?, seconds: input.long()? })
    }
}

impl From<&Bounds> for Room {
    fn from(bounds: &Bounds) -> Self {
        Self { memory: bounds.memory, seconds: bounds.processor.as_secs().max(1) }
    }
}

/// Closes this process off, but for `way`: before anything of the file is
/// read, and if it fails nothing may be. What needs more memory than there is
/// room for ends the program from here on, with the bytes `too_much` makes of
/// a sentence as the last ones to `output`.
pub fn close(
    room: Room,
    way: Way,
    output: &File,
    too_much: impl FnOnce(&str) -> Vec<u8>,
) -> Result<(), Open> {
    let Room { memory, seconds } = room;
    let output = output.try_clone().map_err(|_| Open)?;
    let sentence =
        format!("This file needs more than {} of memory to show, so it wasn't read.", size(memory));
    memory::limit(memory, output, too_much(&sentence));
    closed::close(memory, seconds, way)
}
