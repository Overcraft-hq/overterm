//! Which preview a file gets: by its name and its first bytes, and nowhere
//! else.

use std::io::Read as _;
use std::path::Path;

use overterm_model3d::Format;
use overterm_pictures::Coding;
use overterm_table::Written;

use crate::office;

/// How many of a file's first bytes [`Preview::of`] looks at.
pub const HEAD: usize = 4096;

/// How a file is shown other than as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Model(Format),
    Picture(Coding),
    /// Rows of cells.
    Table(Written),
    /// PDF.
    Pages,
    /// What office programs write.
    Office,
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
        if let Some(written) = Written::of_extension(&extension) {
            // One in UTF-16 is known by its first two.
            let is_text = is_text || head.starts_with(b"\xFF\xFE") || head.starts_with(b"\xFE\xFF");
            return is_text.then_some(Self { kind: Kind::Table(written), is_text });
        }
        // Some have a few bytes of something else before their first line.
        let is_pdf = head.windows(5).take(1024).any(|five| five == b"%PDF-");
        if head.starts_with(b"%PDF-") || (extension == "pdf" && (is_pdf || !is_text)) {
            return Some(Self { kind: Kind::Pages, is_text: false });
        }
        if office::is_one(&extension, head) {
            return Some(Self { kind: Kind::Office, is_text: false });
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
        let about = std::fs::metadata(path);
        if about.as_ref().is_ok_and(|about| about.is_dir()) {
            let extension = path.extension()?.to_string_lossy().to_lowercase();
            return office::is_folder(&extension)
                .then_some(Self { kind: Kind::Office, is_text: false });
        }
        // Anything but a file, a pipe above all, would have us wait for it.
        if about.is_ok_and(|about| about.is_file())
            && let Ok(file) = std::fs::File::open(path)
        {
            let _ = file.take(HEAD as u64).read_to_end(&mut head);
        }
        Self::of(path, &head)
    }

    /// It shows a text that somebody changes as it is by now, not as its file
    /// was saved.
    pub fn is_of_the_text(&self) -> bool {
        matches!(self.kind, Kind::Table(_))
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
    fn rows_are_a_table_by_their_name() {
        let table = |written| Some((Kind::Table(written), true));
        assert_eq!(kind("a/Rows.CSV", b"a,b\n1,2"), table(Written::Separated(b',')));
        assert_eq!(kind("a.tsv", b"a\tb"), table(Written::Separated(b'\t')));
        assert_eq!(kind("a.tab", b""), table(Written::Separated(b'\t')));
        assert_eq!(kind("a.jsonl", b"{}"), table(Written::Objects));
        assert_eq!(kind("a.ndjson", b"{}"), table(Written::Objects));
        assert_eq!(kind("a.csv", b"\xFF\xFEa\0,\0"), table(Written::Separated(b',')));
        assert!(Preview::of(Path::new("a.csv"), b"a").unwrap().is_first());
    }

    #[test]
    fn a_paper_is_known_by_its_first_line_or_its_name() {
        let pages = Some((Kind::Pages, false));
        assert_eq!(kind("a.pdf", b"%PDF-1.7\n1 0 obj"), pages);
        assert_eq!(kind("a.PDF", b"\r\n\r\n%PDF-1.3\r"), pages);
        assert_eq!(kind("drawing.ai", b"%PDF-1.5\r%\xE2\xE3"), pages);
        assert_eq!(kind("damaged.pdf", &[0; 9]), pages);
        assert_eq!(kind("about.md", b"It begins with %PDF-1.7"), None);
    }

    #[test]
    fn an_office_document_is_known_by_its_name_and_its_bytes() {
        let office = Some((Kind::Office, false));
        let old = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\0\0";
        for name in ["a.docx", "b.XLSX", "c.pptx", "d.pages", "e.numbers", "f.key", "g.odt"] {
            assert_eq!(kind(name, b"PK\x03\x04\x14\0"), office, "{name}");
        }
        for name in ["a.doc", "b.xls", "c.ppt", "d.pot", "locked.docx"] {
            assert_eq!(kind(name, old), office, "{name}");
        }
        for (name, head) in [
            ("server.key", &b"-----BEGIN PRIVATE KEY-----"[..]),
            ("server.key", b"\x30\x82\x04\xA4\x02\x01\0"),
            ("de.pot", b"msgid \"\""),
            ("graph.dot", b"digraph {}"),
            ("letter.doc", b"{\\rtf1 "),
            ("report.xls", b"<html><table>"),
            ("empty.docx", b""),
            ("part.zip", b"PK\x03\x04"),
            ("part.xls", b"version https://git-lfs.github.com/spec/v1\noid sha256:"),
        ] {
            assert_eq!(kind(name, head), None, "{name}");
        }
    }

    #[test]
    fn a_folder_is_a_document_by_its_name() {
        let folder = tempfile::tempdir().unwrap();
        for (name, is_one) in [("a.rtfd", true), ("b.Pages", true), ("c.docx", false), ("d", false)]
        {
            let path = folder.path().join(name);
            std::fs::create_dir(&path).unwrap();
            let kind = Preview::of_file(&path).map(|preview| (preview.kind, preview.is_text));
            assert_eq!(kind, is_one.then_some((Kind::Office, false)), "{name}");
        }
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
            ("rows.csv", b"version https://git-lfs.github.com/spec/v1\noid sha256:"),
            ("rows.csv", b"a,\0"),
            ("rows.json", b"{}"),
            ("paper.pdf", b"to be written"),
            ("core", b"\x7fELF\x02\0\0"),
            ("empty.png", b""),
        ] {
            assert_eq!(kind(name, head), None, "{name}");
        }
    }
}
