//! Which preview a file gets: by its name and its first bytes, and nowhere
//! else. Tables, PDF and office documents will each be a case more here.

use std::io::Read as _;
use std::path::Path;

use overterm_model3d::Format;
use overterm_pictures::Coding;

/// How many of a file's first bytes [`Preview::of`] looks at.
pub const HEAD: usize = 4096;

/// How a file is shown other than as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Model(Format),
    Picture(Coding),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    pub kind: Kind,
    /// The file is text too: a person may want to read and change that.
    pub is_text: bool,
}

impl Preview {
    /// None for a file that is text, or that nothing here shows.
    pub fn of(path: &Path, head: &[u8]) -> Option<Self> {
        let is_text = !head.contains(&0) && !head.starts_with(b"\x89PNG");
        // What git keeps in the place of a large file until it is fetched.
        if head.starts_with(b"version https://git-lfs.github.com/spec/") {
            return None;
        }
        let name = path.file_name()?.to_string_lossy();
        let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if let Some(coding) = Coding::of(&extension, head) {
            let is_text = coding == Coding::Svg;
            return Some(Self { kind: Kind::Picture(coding), is_text });
        }
        let named = Format::of_extension(&extension)?;
        // A file may be named after another format than it is in.
        let format = Format::of(&name, head).unwrap_or(named);
        let is_text = is_text && Format::may_be_text(&extension);
        Some(Self { kind: Kind::Model(format), is_text })
    }

    /// The same, having read as much of the file: for a thread that may wait.
    pub fn of_file(path: &Path) -> Option<Self> {
        let mut head = Vec::new();
        // Anything but a file, a pipe above all, would have us wait for it.
        if std::fs::metadata(path).is_ok_and(|about| about.is_file())
            && let Ok(file) = std::fs::File::open(path)
        {
            let _ = file.take(HEAD as u64).read_to_end(&mut head);
        }
        Self::of(path, &head)
    }

    /// Shown this way when it is opened, not as its text: everything but an
    /// SVG, which is opened to be changed more often than to be looked at.
    pub fn is_first(&self) -> bool {
        self.kind != Kind::Picture(Coding::Svg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str, head: &[u8]) -> Option<(Kind, bool)> {
        Preview::of(Path::new(name), head).map(|preview| (preview.kind, preview.is_text))
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF";

    #[test]
    fn a_model_is_known_by_its_name_and_is_text_by_its_bytes() {
        let model = |format, is_text| Some((Kind::Model(format), is_text));
        assert_eq!(kind("a/Part.STL", b"solid part\nfacet"), model(Format::Stl, true));
        assert_eq!(kind("part.stl", &[0; 90]), model(Format::Stl, false));
        assert_eq!(kind("part.3mf", b"PK\x03\x04"), model(Format::ThreeMf, false));
        assert_eq!(kind("part.stp", b"ISO-10303-21;"), model(Format::Step, true));
        assert_eq!(kind("tower.obj", b"v 0 0 0\n"), model(Format::Obj, true));
        assert_eq!(kind("scene.glb", b"glTF\x02\0\0\0"), model(Format::Glb, false));
        assert_eq!(kind("tower.mtl", b"newmtl red"), None);
    }

    #[test]
    fn a_picture_is_known_by_its_bytes_whatever_it_is_called() {
        let picture = |coding| Some((Kind::Picture(coding), false));
        assert_eq!(kind("a.png", PNG), picture(Coding::Png));
        assert_eq!(kind("a.png", JPEG), picture(Coding::Jpeg));
        assert_eq!(kind("screenshot", PNG), picture(Coding::Png));
        assert_eq!(kind("a.JPG", JPEG), picture(Coding::Jpeg));
        assert_eq!(kind("a.gif", b"GIF89a\x01\0"), picture(Coding::Gif));
        assert_eq!(kind("a.webp", b"RIFF\x10\0\0\0WEBPVP8 "), picture(Coding::Webp));
        assert_eq!(kind("a.tif", b"II*\0\x08\0\0\0"), picture(Coding::Tiff));
        assert_eq!(kind("favicon.ico", b"\0\0\x01\0\x01\0"), picture(Coding::Ico));
        assert_eq!(kind("a.bmp", b"BM\x10\0\0\0"), picture(Coding::Bmp));
        assert_eq!(kind("a.heic", b"\0\0\0\x18ftypheic"), picture(Coding::Heic));
        // Damaged, and still nothing an editor could show.
        assert_eq!(kind("a.png", &[0; 20]), picture(Coding::Png));
    }

    #[test]
    fn a_drawing_is_text_first() {
        let svg = Preview::of(Path::new("logo.svg"), b"<svg xmlns=").unwrap();
        assert_eq!((svg.kind, svg.is_text), (Kind::Picture(Coding::Svg), true));
        assert!(!svg.is_first());
        assert!(Preview::of(Path::new("a.stl"), b"solid a").unwrap().is_first());
    }

    #[test]
    fn text_stays_text() {
        for (name, head) in [
            ("main.rs", &b"fn main() {}"[..]),
            ("BM.md", b"BM is no picture"),
            ("photo.png", b"version https://git-lfs.github.com/spec/v1\noid sha256:"),
            ("part.stl", b"version https://git-lfs.github.com/spec/v1\noid sha256:"),
            ("notes.png", b"to be drawn"),
            ("rows.csv", b"a,b\n1,2"),
            ("paper.pdf", b"%PDF-1.7"),
            ("core", b"\x7fELF\x02\0\0"),
            ("empty.png", b""),
        ] {
            assert_eq!(kind(name, head), None, "{name}");
        }
    }
}
