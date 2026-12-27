//! How long pictures take to be read, the process and all: `read <reader>
//! <times> <file>…`, the reader being `overterm-picture`. A line for each: the
//! fastest and the middle one of all times.

use std::path::Path;
use std::time::Instant;

use overterm_pictures::{Coding, Reader};
use overterm_platform::process::{Processes, warden::Guard};
use overterm_reader::Cancel;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [reader, times, files @ ..] = &*arguments else {
        panic!("read <reader> <times> <file>…")
    };
    let times: usize = times.parse().expect("a number");
    let reader = Reader::new(Processes::new(Guard::Nobody).expect("processes"), reader);
    for file in files {
        let path = Path::new(file);
        let extension = path.extension().and_then(|text| text.to_str()).unwrap_or_default();
        let mut taken = Vec::new();
        let mut size = Err(String::new());
        for _ in 0..times.max(1) {
            let started = Instant::now();
            let read = reader.file(path, extension, Coding::Png, &Cancel::new());
            taken.push(started.elapsed());
            size = read.map(|read| read.size);
        }
        taken.sort();
        println!("{file}: {size:?} {:.1?}, {:.1?}", taken[0], taken[taken.len() / 2]);
    }
}
