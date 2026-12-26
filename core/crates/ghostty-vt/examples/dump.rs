//! What a terminal holds after a program's output, as text (`Terminal::dump`):
//!
//!     cargo run -p ghostty-vt --example dump -- 80x24 < output

use ghostty_vt::{Options, Size, Terminal};
use std::io::{Read as _, Write as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let asked = std::env::args().nth(1).unwrap_or_else(|| "80x24".into());
    let (cols, rows) = asked.split_once('x').ok_or("the size is <columns>x<rows>")?;
    let size = Size { cols: cols.parse()?, rows: rows.parse()?, ..Size::default() };
    let mut terminal = Terminal::new(&Options { size, ..Options::default() })?;
    let mut output = Vec::new();
    std::io::stdin().lock().read_to_end(&mut output)?;
    terminal.feed(&output);
    std::io::stdout().write_all(terminal.dump().as_bytes())?;
    Ok(())
}
