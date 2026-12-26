//! Images by the Kitty graphics protocol.

mod common;

use common::{fed, options, replies, terminal};
use ghostty_vt::{Layer, Options, Terminal};
use std::sync::Arc;

fn base64(bytes: &[u8]) -> String {
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|three| {
            let bits = three.iter().fold(0_u32, |bits, byte| bits << 8 | u32::from(*byte));
            let bits = bits << (8 * (3 - three.len()));
            (0..4).map(move |place| {
                let letter = letters[(bits >> (18 - 6 * place) & 63) as usize];
                if place <= three.len() { char::from(letter) } else { '=' }
            })
        })
        .collect()
}

fn png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().expect("written").write_image_data(pixels).expect("written");
    bytes
}

#[test]
fn an_image_is_placed_and_moves_with_the_text() {
    let mut terminal = fed(20, 5, "ab");
    let pixels = [1, 2, 3, 4, 5, 6];
    let send = format!("\x1b_Ga=T,f=24,s=2,v=1,i=7,c=2,r=2;{}\x1b\\", base64(&pixels));
    assert_eq!(replies(&mut terminal, &send), "\x1b_Gi=7;OK\x1b\\");
    let frame = terminal.frame();
    let [placement] = &frame.images[..] else { panic!("{:?}", frame.images) };
    assert_eq!((placement.col, placement.row, placement.layer), (2, 0, Layer::AboveText));
    assert_eq!((placement.size, placement.source), ((20, 40), (0, 0, 2, 1)));
    let image = &placement.image;
    assert_eq!((image.id, image.width, image.height), (7, 2, 1));
    assert_eq!(image.pixels.take().unwrap(), [1, 2, 3, 255, 4, 5, 6, 255]);
    assert!(image.pixels.take().is_none());

    // Scrolled up a line, with the same pixels and no copy of them.
    terminal.feed(b"\x1b[5;1H\r\n");
    let moved = terminal.frame();
    assert_eq!(moved.images[0].row, -1);
    terminal.feed(b"\x1b[4;1H\x1b_Ga=p,i=7,z=-1,q=2\x1b\\");
    let frame = terminal.frame();
    assert!(frame.images.iter().all(|placed| Arc::ptr_eq(&placed.image, image)));
    assert_eq!(frame.images[0].layer, Layer::BelowText);
    terminal.feed(b"\x1b_Ga=d\x1b\\");
    assert_eq!(terminal.frame().images.len(), 0);
}

#[test]
fn a_png_is_decoded_and_a_false_one_refused() {
    let mut terminal = terminal(20, 5);
    let pixels = [9, 8, 7, 255, 1, 2, 3, 128];
    let send = |bytes: &[u8]| format!("\x1b_Ga=T,f=100,i=1;{}\x1b\\", base64(bytes));
    let whole = png(1, 2, &pixels);
    assert_eq!(replies(&mut terminal, &send(&whole)), "\x1b_Gi=1;OK\x1b\\");
    assert_eq!(terminal.frame().images[0].image.pixels.take().unwrap(), pixels);
    let mut huge = whole.clone();
    huge[16..24].copy_from_slice(&[0, 0, 0x27, 0x10, 0, 0, 0x27, 0x10]);
    for bad in [&whole[..whole.len() / 2], b"not a png", &huge] {
        let answer = replies(&mut terminal, &send(bad));
        assert!(!answer.contains("OK"), "{answer:?}");
    }
}

#[test]
fn an_animation_says_when_to_draw_again() {
    let mut terminal = terminal(20, 5);
    let (one, two) = (base64(&[1, 1, 1, 255]), base64(&[2, 2, 2, 255]));
    terminal.feed(format!("\x1b_Ga=T,f=32,s=1,v=1,i=3,q=2;{one}\x1b\\").as_bytes());
    assert_eq!(terminal.frame().again_at, None);
    terminal.feed(format!("\x1b_Ga=f,f=32,s=1,v=1,i=3,z=20,q=2;{two}\x1b\\").as_bytes());
    terminal.feed(b"\x1b_Ga=a,i=3,r=1,z=20,q=2\x1b\\\x1b_Ga=a,i=3,s=3,v=1,q=2\x1b\\");
    let mut seen = Vec::new();
    for _ in 0..10 {
        let frame = terminal.frame();
        if let Some(pixels) = frame.images[0].image.pixels.take()
            && !seen.contains(&pixels[0])
        {
            seen.push(pixels[0]);
        }
        let again = frame.again_at.expect("it plays");
        std::thread::sleep(again.saturating_duration_since(std::time::Instant::now()));
    }
    seen.sort_unstable();
    assert_eq!(seen, [1, 2]);
}

#[test]
fn images_keep_to_their_limit() {
    let limited = Options { image_bytes: 1 << 20, ..options(20, 5) };
    let mut terminal = Terminal::new(&limited).expect("made");
    let pixels = base64(&vec![7; 256 * 256 * 4]);
    for id in 1..=20 {
        let mut more = pixels.as_bytes().chunks(4096).peekable();
        let mut control = format!("a=T,f=32,s=256,v=256,i={id},q=2,");
        while let Some(chunk) = more.next() {
            let last = u8::from(more.peek().is_some());
            terminal.feed(format!("\x1b_G{control}m={last};").as_bytes());
            terminal.feed(chunk);
            terminal.feed(b"\x1b\\");
            control.clear();
        }
        assert!(terminal.memory().images <= 1 << 20);
    }
    assert!(!terminal.frame().images.is_empty());

    // Another limit is for what is there too, and for the other screen.
    terminal.set_image_bytes(300_000).expect("set");
    let held = terminal.memory().images;
    assert!((1..=300_000).contains(&held), "{held}");
    assert_eq!(terminal.frame().images.len(), 1);
    terminal.set_image_bytes(0).expect("set");
    assert_eq!(terminal.memory().images, 0);
    assert_eq!(terminal.frame().images.len(), 0);
    let one = format!("\x1b_Ga=T,f=24,s=1,v=1,i=1;{}\x1b\\", base64(&[1, 2, 3]));
    terminal.feed(format!("\x1b[?1049h{one}").as_bytes());
    assert_eq!(terminal.frame().images.len(), 0);
    terminal.set_image_bytes(1 << 20).expect("set");
    terminal.feed(one.as_bytes());
    assert_eq!(terminal.frame().images.len(), 1);

    let none = Options { image_bytes: 0, ..options(20, 5) };
    let mut terminal = Terminal::new(&none).expect("made");
    terminal.feed(format!("\x1b_Ga=T,f=24,s=1,v=1,i=1;{}\x1b\\", base64(&[1, 2, 3])).as_bytes());
    assert_eq!(terminal.frame().images.len(), 0);
}

#[test]
fn a_file_a_program_names_is_not_read() {
    let folder = std::env::temp_dir().join(format!("ghostty-vt-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let file = folder.join("tty-graphics-protocol.png");
    std::fs::write(&file, png(1, 1, &[1, 2, 3, 4])).expect("written");
    let name = base64(file.to_str().expect("text").as_bytes());
    let mut terminal = terminal(20, 5);
    for medium in ["f", "t", "s"] {
        let send = format!("\x1b_Ga=T,f=100,t={medium},i=1;{name}\x1b\\");
        let answer = replies(&mut terminal, &send);
        assert!(!answer.contains("OK"), "{medium}: {answer:?}");
    }
    assert!(file.exists(), "nor deleted");
    assert_eq!(terminal.frame().images.len(), 0);
    std::fs::remove_dir_all(&folder).expect("removed");
}
