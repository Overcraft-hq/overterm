//! Writes a file of every format to look at into a folder: `fixtures
//! <folder>`; and rings of so many triangles, for timing: `fixtures <folder>
//! 1000000 5000000`.

#[path = "../tests/models/fixtures.rs"]
mod fixtures;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(arguments.next().expect("a folder"));
    for file in fixtures::write(&folder) {
        println!("{}", file.display());
    }
    for count in arguments {
        let file = folder.join(format!("ring-{count}.stl"));
        let count = count.parse().expect("how many triangles");
        std::fs::write(&file, fixtures::large_stl(count)).expect("the file");
        println!("{}", file.display());
    }
}
