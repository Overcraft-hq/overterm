//! What a picture is written in.

/// In the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coding {
    Png,
    Jpeg,
    Gif,
    Webp,
    Tiff,
    Bmp,
    Ico,
    /// Read on macOS alone, by its own decoder: no other has a licence we can
    /// ship.
    Heic,
    Svg,
}

impl Coding {
    /// For the way to the process that reads.
    pub(crate) const ALL: [Self; 9] = [
        Self::Png,
        Self::Jpeg,
        Self::Gif,
        Self::Webp,
        Self::Tiff,
        Self::Bmp,
        Self::Ico,
        Self::Heic,
        Self::Svg,
    ];

    /// Why none of these is shown on this system.
    pub(crate) fn refused(self) -> Option<&'static str> {
        (self == Self::Heic && !cfg!(target_os = "macos"))
            .then_some("Overterm can't show HEIC pictures here yet.")
    }

    /// By the first bytes if they say so, whatever the file is called; by the
    /// name (its extension, in small letters) if they don't, but for text:
    /// that is no picture, except the one that is.
    pub fn of(extension: &str, head: &[u8]) -> Option<Self> {
        if let Some(coding) = Self::of_bytes(head) {
            return Some(coding);
        }
        let named = Self::of_extension(extension)?;
        let is_text = !head.contains(&0);
        match named {
            Self::Svg => is_text.then_some(Self::Svg),
            // Two letters, or two numbers: too little without the name.
            Self::Bmp if head.starts_with(b"BM") => Some(Self::Bmp),
            _ => (!is_text).then_some(named),
        }
    }

    fn of_extension(extension: &str) -> Option<Self> {
        Some(match extension {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "gif" => Self::Gif,
            "webp" => Self::Webp,
            "tif" | "tiff" => Self::Tiff,
            "bmp" => Self::Bmp,
            "ico" => Self::Ico,
            "heic" | "heif" => Self::Heic,
            "svg" => Self::Svg,
            _ => return None,
        })
    }

    fn of_bytes(head: &[u8]) -> Option<Self> {
        let is_box = |brands: &[&[u8; 4]]| {
            head.get(4..8) == Some(b"ftyp")
                && head.get(8..12).is_some_and(|brand| brands.iter().any(|one| *one == brand))
        };
        Some(match head {
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Self::Png,
            [0xFF, 0xD8, 0xFF, ..] => Self::Jpeg,
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Self::Gif,
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Self::Webp,
            [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Self::Tiff,
            _ if is_box(&[b"heic", b"heix", b"heim", b"heis", b"hevc", b"mif1", b"msf1"]) => {
                Self::Heic
            }
            _ => return None,
        })
    }
}
