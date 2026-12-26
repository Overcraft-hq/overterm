use crate::cad;
use crate::stl;

/// The formats that open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Stl,
    ThreeMf,
    Step,
    Iges,
    Brep,
    Obj,
    Ply,
    Gltf,
    Glb,
    Usd,
}

impl Format {
    pub const ALL: [Self; 10] = [
        Self::Stl,
        Self::ThreeMf,
        Self::Step,
        Self::Iges,
        Self::Brep,
        Self::Obj,
        Self::Ply,
        Self::Gltf,
        Self::Glb,
        Self::Usd,
    ];

    /// By a file's extension, for a list that must not open it. `obj` is an
    /// object file's too: [`Format::of`] looks.
    pub fn of_extension(extension: &str) -> Option<Self> {
        Some(match &*extension.to_ascii_lowercase() {
            "stl" => Self::Stl,
            "3mf" => Self::ThreeMf,
            "step" | "stp" => Self::Step,
            "iges" | "igs" => Self::Iges,
            "brep" | "brp" => Self::Brep,
            "obj" => Self::Obj,
            "ply" => Self::Ply,
            "gltf" => Self::Gltf,
            "glb" => Self::Glb,
            "usd" | "usda" | "usdc" | "usdz" => Self::Usd,
            _ => return None,
        })
    }

    /// By what `name`, or a path, ends with.
    pub(crate) fn of_name(name: &str) -> Option<Self> {
        let name = name.rsplit(['/', '\\']).next()?;
        Self::of_extension(name.rsplit_once('.')?.1)
    }

    /// What `bytes` are, whatever they are called; by the name where the
    /// bytes don't say. `name` may be a path.
    pub fn of(name: &str, bytes: &[u8]) -> Option<Self> {
        let named = Self::of_name(name);
        Self::said_by(bytes, named).or(named)
    }

    fn said_by(bytes: &[u8], named: Option<Self>) -> Option<Self> {
        let head = bytes[..bytes.len().min(1024)].trim_ascii_start();
        if bytes.starts_with(b"glTF") {
            Some(Self::Glb)
        } else if bytes.starts_with(b"PXR-USDC") || head.starts_with(b"#usda") {
            Some(Self::Usd)
        } else if head.starts_with(b"ply\n") || head.starts_with(b"ply\r") {
            Some(Self::Ply)
        } else if cad::looks_like_step(bytes) {
            Some(Self::Step)
        } else if cad::looks_like_brep(bytes) {
            Some(Self::Brep)
        } else if named.is_none() && bytes.starts_with(b"PK\x03\x04") {
            // Which of the two zips: a USDZ's first file is its scene.
            let first = &bytes[..bytes.len().min(300)];
            Some(if first.windows(4).any(|part| part == b".usd") {
                Self::Usd
            } else {
                Self::ThreeMf
            })
        } else if named.is_none() && (head.starts_with(b"solid") || stl::is_whole_binary(bytes)) {
            Some(Self::Stl)
        } else {
            None
        }
    }

    /// As a sentence names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Stl => "STL",
            Self::ThreeMf => "3MF",
            Self::Step => "STEP",
            Self::Iges => "IGES",
            Self::Brep => "BREP",
            Self::Obj => "OBJ",
            Self::Ply => "PLY",
            Self::Gltf | Self::Glb => "glTF",
            Self::Usd => "USD",
        }
    }

    /// Whether a file of `extension` may be text: an editor then tries, and
    /// its bytes decide (an STL, a PLY and a `.usd` are either).
    pub fn may_be_text(extension: &str) -> bool {
        !matches!(&*extension.to_ascii_lowercase(), "3mf" | "glb" | "usdz" | "usdc")
    }

    /// Exact surfaces, made triangles.
    pub fn is_cad(self) -> bool {
        matches!(self, Self::Step | Self::Iges | Self::Brep)
    }

    /// Reads files beside its own: an OBJ's materials, a glTF's buffers, a
    /// USD's layers and pictures.
    pub fn has_siblings(self) -> bool {
        matches!(self, Self::Obj | Self::Gltf | Self::Usd)
    }
}
