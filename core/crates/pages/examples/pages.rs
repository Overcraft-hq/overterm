//! What a document is and how long it takes, the process and all: `pages
//! <reader> <pixels a point> <file>…`, the reader being `overterm-page`. Each
//! page is drawn once; `words` in place of the number says what is on them.

use std::path::Path;
use std::time::{Duration, Instant};

use overterm_pages::{Area, MOST, Password, Reader, SIDE};
use overterm_platform::process::{Processes, warden::Guard};
use overterm_reader::Cancel;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [reader, scale, files @ ..] = &*arguments else {
        panic!("pages <reader> <pixels a point> <file>…")
    };
    let reader = Reader::new(Processes::new(Guard::Nobody).expect("processes"), reader);
    let cancel = Cancel::new();
    for file in files {
        let begun = Instant::now();
        let mut document = match reader.open(Path::new(file), &Password::default(), &cancel) {
            Ok(document) => document,
            Err(why) => {
                println!("{file}: {why:?}");
                continue;
            }
        };
        let opened = begun.elapsed();
        let pages = document.pages().clone();
        let (mut longest, mut undone) = (Duration::ZERO, Vec::new());
        let begun = Instant::now();
        for (number, page) in pages.iter().enumerate() {
            let turn = Instant::now();
            if scale == "words" {
                match document.read(number, &cancel) {
                    Ok(letters) => println!("--- {}\n{}", number + 1, letters.text),
                    Err(why) => undone.push((number, why)),
                }
                continue;
            }
            let scale: f32 = scale.parse().expect("a number");
            let side = |side: f32| ((side * scale) as u32).clamp(1, SIDE);
            let width = side(page.width);
            let height = side(page.height).min(MOST / width);
            let area = Area { page: number as u32, scale, left: 0, top: 0, width, height };
            if let Err(why) = document.draw(&area, &cancel) {
                undone.push((number, why));
            }
            longest = longest.max(turn.elapsed());
        }
        println!(
            "{file}: {} pages, opened in {opened:.1?}, all in {:.1?}, the longest {longest:.1?} {undone:?}",
            pages.len(),
            begun.elapsed()
        );
    }
}
