//! Files cut, bent, and made to do harm.

use std::time::{Duration, Instant};

use overterm_model3d::{Folder, Format, Kind, Limits, NoSiblings, Refusal, Siblings};

use crate::fixtures::{self, MODEL_OPEN, mesh_xml, three_mf_of, zip};
use crate::{alone, on_disk, read_with, sentence};

/// A file that is a model without what was wrong, or a sentence.
fn survives(name: &str, bytes: impl AsRef<[u8]>) {
    let _ = alone(name, bytes);
}

// STL.

#[test]
fn a_damaged_stl_says_so() {
    let whole = fixtures::binary_stl();
    let cut = alone("a.stl", &whole[..84 + 50 * 10 + 7]).unwrap();
    assert_eq!(cut.triangles(), 10);
    assert!(cut.notes.iter().any(|note| note.contains("cut short")), "{:?}", cut.notes);
    sentence("a.stl", "solid nothing\nendsolid nothing\n");
    sentence("a.stl", "solid x facet normal 0 0 0 outer loop vertex a b c");
    sentence("a.stl", [0xFF; 300]);
    let mut claims = whole.clone();
    claims[80..84].fill(0xFF);
    assert_eq!(alone("a.stl", claims).unwrap().triangles(), 24, "what is there, not what it says");
    let mut broken = whole;
    broken[96..100].copy_from_slice(&f32::NAN.to_le_bytes());
    if let Ok(model) = alone("a.stl", broken) {
        assert!(model.meshes[0].positions.iter().flatten().all(|value| value.is_finite()));
    }
}

#[test]
fn more_than_the_limits_is_refused_plainly() {
    let limits = Limits { triangles: 11, ..Limits::default() };
    for (name, data) in fixtures::all() {
        // Two alone have fewer; three are no models.
        if !matches!(name, "square.brep" | "paint.mtl" | "checks.png" | "table.bin" | "table.gltf")
        {
            let error = read_with(name, &data, &NoSiblings, &limits).expect_err(name);
            assert_eq!(error.kind, Kind::TooLarge, "{name}");
            assert!(error.sentence.contains("more than 11."), "{name}: {}", error.sentence);
        }
    }
    let limits = Limits { file_bytes: 1 << 10, cad_bytes: 1 << 11, ..Limits::default() };
    let error = read_with("a.stl", &fixtures::binary_stl(), &NoSiblings, &limits).unwrap_err();
    assert_eq!(error.sentence, "Too large to show here: STL files over 1 KB aren't read.");
    let error = read_with("a.stp", fixtures::step().as_bytes(), &NoSiblings, &limits).unwrap_err();
    assert_eq!(error.sentence, "Too large to show here: STEP files over 2 KB aren't read.");
}

// OBJ.

#[test]
fn an_obj_reads_nothing_outside_its_folder() {
    let outside = tempfile::tempdir().unwrap();
    let inside = outside.path().join("in");
    std::fs::create_dir(&inside).unwrap();
    let secret = outside.path().join("secret.mtl");
    std::fs::write(&secret, fixtures::MTL).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret, inside.join("link.mtl")).unwrap();
    let secret = secret.to_str().unwrap();
    let file = inside.join("a.obj");
    for name in [
        "../secret.mtl",
        secret,
        "link.mtl",
        "x/../../secret.mtl",
        "~/secret.mtl",
        &format!("file://{secret}"),
        "..\\secret.mtl",
    ] {
        std::fs::write(&file, fixtures::obj().replace("paint.mtl", name)).unwrap();
        assert!(Folder::of(&file).unwrap().read(name, 1 << 20).is_err(), "{name}");
        let model = on_disk(&file).unwrap();
        assert_eq!(model.triangles(), 24);
        assert!(model.meshes.iter().all(|mesh| mesh.color.is_none() && mesh.texture.is_none()));
        assert!(!model.notes.is_empty(), "said that {name} wasn't read");
    }
    assert_eq!(Folder::of(&file).unwrap().read(".", 1 << 20), Err(Refusal::Outside));
}

#[test]
fn a_damaged_obj_says_so() {
    assert!(sentence("a.obj", "v 0 0 0\nv 1 0 0\nf 1 2 9\n").contains("damaged"));
    sentence("a.obj", "v 0 0 0\nf 1 1 0\n");
    sentence("a.obj", "v x y z\nf 1 2 3\n");
    sentence("a.obj", "hello\n");
    sentence("a.obj", "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 99999999999999999999 1 2\n");
}

// PLY.

#[test]
fn a_damaged_ply_says_so() {
    for is_binary in [false, true] {
        let whole = fixtures::ply(is_binary);
        sentence("a.ply", &whole[..whole.len() - 20]);
    }
    let xyz = "property float x\nproperty float y\nproperty float z\n";
    sentence(
        "a.ply",
        format!("ply\nformat ascii 1.0\nelement vertex 99999999999\n{xyz}end_header\n"),
    );
    sentence("a.ply", "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nend_header\n1\n");
    sentence("a.ply", "ply\n");
    sentence("a.ply", "not one");
    let text = String::from_utf8(fixtures::ply(false)).unwrap();
    assert!(text.contains("3 0 2 3\n"));
    assert!(sentence("a.ply", text.replace("3 0 2 3\n", "3 0 2 300\n")).contains("damaged"));
}

// 3MF.

fn three_mf(body: &str) -> Vec<u8> {
    three_mf_of(&format!("{MODEL_OPEN}{body}"), &[])
}

#[test]
fn a_hostile_3mf_is_a_sentence() {
    // A bomb: megabytes of nothing in a few kilobytes, over a small limit.
    let limits = Limits { unpacked_bytes: 1 << 20, ..Limits::default() };
    let bomb = three_mf(&(" ".repeat(4 << 20) + "</model>"));
    assert!(bomb.len() < 20_000);
    let error = read_with("a.3mf", &bomb, &NoSiblings, &limits).unwrap_err();
    assert!(error.sentence.contains("unpacks to more than"), "{error}");
    // A document type: entities, inside or out, are never read.
    let entity = r#"<?xml version="1.0"?><!DOCTYPE model [<!ENTITY a "aaaa"><!ENTITY x SYSTEM "file:///etc/passwd">]><model>&x;</model>"#;
    sentence("a.3mf", three_mf_of(entity, &[]));
    // Nested without end.
    assert!(sentence("a.3mf", three_mf(&"<a>".repeat(100_000))).contains("deep"));
    // Made of itself; made of one that isn't there.
    let circle = r#"<resources><object id="1"><components><component objectid="1"/></components></object></resources><build><item objectid="1"/></build></model>"#;
    assert!(sentence("a.3mf", three_mf(circle)).contains("circle"));
    let absent = circle.replace(r#"component objectid="1""#, r#"component objectid="7""#);
    sentence("a.3mf", three_mf(&absent));
    sentence("a.3mf", three_mf(r#"<resources/><build><item objectid="7"/></build></model>"#));
    // Two of two of two…: 2³⁰ of a box.
    let mut doubling =
        format!(r#"<resources><object id="1">{}</object>"#, mesh_xml([1.; 3], |_| ""));
    for id in 2..=31 {
        let one = format!(r#"<component objectid="{}"/>"#, id - 1);
        doubling += &format!(r#"<object id="{id}"><components>{one}{one}</components></object>"#);
    }
    doubling += r#"</resources><build><item objectid="31"/></build></model>"#;
    let started = Instant::now();
    assert!(sentence("a.3mf", three_mf(&doubling)).contains("Too many"));
    assert!(started.elapsed() < Duration::from_secs(5));
    // A point and a place that aren't.
    let mesh = r#"<resources><object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/></vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources><build><item objectid="1"/></build></model>"#;
    assert!(sentence("a.3mf", three_mf(mesh)).contains("damaged"));
    sentence("a.3mf", three_mf(&mesh.replace(r#"x="0""#, r#"x="nan""#)));
    let place = r#"<item objectid="1" transform="1 2 3""#;
    sentence("a.3mf", three_mf(&mesh.replace(r#"<item objectid="1""#, place)));
}

#[test]
fn a_broken_zip_is_a_sentence() {
    let whole = fixtures::three_mf();
    for length in [0, 3, 22, whole.len() / 2, whole.len() - 1] {
        sentence("a.3mf", &whole[..length]);
    }
    sentence("a.3mf", zip(&[("readme.txt", b"hi")], false));
    for at in (0..whole.len()).step_by(3) {
        let mut bent = whole.clone();
        bent[at] ^= 0xFF;
        survives("a.3mf", bent);
    }
}

// glTF.

#[test]
fn a_gltf_reads_nothing_outside_its_folder_and_no_network() {
    let outside = tempfile::tempdir().unwrap();
    let inside = outside.path().join("in");
    std::fs::create_dir(&inside).unwrap();
    std::fs::write(outside.path().join("table.bin"), fixtures::gltf_buffer()).unwrap();
    let whole = outside.path().join("table.bin");
    let file = inside.join("a.gltf");
    for name in [
        "../table.bin",
        "%2e%2e/table.bin",
        whole.to_str().unwrap(),
        "https://example.com/table.bin",
        "missing.bin",
    ] {
        std::fs::write(&file, fixtures::gltf(Some(&name.replace('\\', "\\\\")))).unwrap();
        on_disk(&file).expect_err(name);
    }
}

#[test]
fn a_damaged_gltf_is_a_sentence() {
    sentence("a.gltf", "{}");
    sentence("a.gltf", "[1");
    sentence("a.glb", &fixtures::glb()[..40]);
    let json = fixtures::gltf(None);
    for (from, to) in [
        ("\"count\":36", "\"count\":3600000000"),
        ("\"count\":36", "\"count\":-3"),
        ("\"byteOffset\":96", "\"byteOffset\":-96"),
        ("\"byteOffset\":96", "\"byteOffset\":160"),
        ("\"bufferView\":1", "\"bufferView\":9"),
        ("\"POSITION\":0", "\"POSITION\":44"),
        ("[1,2,3,4,5]", "[0]"),
        ("\"byteLength\":168", "\"byteLength\":9223372036854775807"),
        ("\"componentType\":5123", "\"componentType\":77"),
        ("\"mesh\":0", "\"mesh\":12"),
    ] {
        assert!(json.contains(from), "{from}");
        survives("a.glb", fixtures::glb_of(&json.replace(from, to), fixtures::gltf_buffer()));
    }
}

// USD.

#[test]
fn a_usd_reads_nothing_outside_its_folder() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("stand.usda"), fixtures::USDA).unwrap();
    let inside = folder.path().join("in");
    std::fs::create_dir(&inside).unwrap();
    let file = inside.join("over.usda");
    let whole = folder.path().join("stand.usda");
    for asset in ["../stand.usda", whole.to_str().unwrap(), "https://example.com/a.usda"] {
        std::fs::write(&file, format!("#usda 1.0\n(\n    subLayers = [@{asset}@]\n)\n")).unwrap();
        let error = on_disk(&file).unwrap_err();
        assert_eq!(error.kind, Kind::Nothing);
        assert!(error.sentence.contains("outside its folder"), "{error}");
    }
}

#[test]
fn a_usd_made_of_itself_ends() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.usda");
    // Itself as its sublayer; itself inside itself, twice at every step; a
    // class that inherits itself.
    std::fs::write(
        &file,
        r#"#usda 1.0
(
    defaultPrim = "A"
    subLayers = [@a.usda@]
)
def Xform "A" (inherits = </A>)
{
    def Cube "Dot" { }
    def "One" (references = [@a.usda@, </A>]) { }
    def "Two" (references = @./a.usda@</A>) { }
}
"#,
    )
    .unwrap();
    let started = Instant::now();
    let _ = on_disk(&file);
    assert!(started.elapsed() < Duration::from_secs(20));
    // Two of two of two…
    let mut text = "#usda 1.0\ndef Xform \"P0\" { def Cube \"C\" { } }\n".to_string();
    for level in 1..40 {
        let one = format!("(references = </P{}>)", level - 1);
        text +=
            &format!("def Xform \"P{level}\" {{ def \"A\" {one} {{ }} def \"B\" {one} {{ }} }}\n");
    }
    let started = Instant::now();
    sentence("a.usda", text);
    assert!(started.elapsed() < Duration::from_secs(20));
    // Nested without end.
    let deep = "#usda 1.0\n".to_string() + &"def \"a\" {\n".repeat(200_000);
    sentence("a.usda", &deep);
    sentence("a.usda", deep + &"}\n".repeat(200_000));
    sentence("a.usda", "#usda 1.0\ndef \"a\" { int x = ".to_string() + &"[".repeat(200_000));
}

// STEP, IGES, BREP.

#[test]
fn a_bent_cad_file_is_a_sentence_or_what_is_left() {
    let step = fixtures::step();
    sentence("a.step", &step[..200]);
    survives("a.step", &step[..step.len() / 2]);
    survives("a.step", step.replace("#20", "#99999"));
    survives("a.step", step.replace("80.", "1.E400"));
    survives("a.igs", fixtures::iges().replace("30.0", "1.E400"));
    survives("a.brep", fixtures::BREP.replace("Curves 4", "Curves 4000000000"));
    survives("a.brep", fixtures::BREP.replace("+2 0 *", "+1 0 *"));
}

#[test]
fn nothing_of_the_kind_is_a_sentence() {
    for name in [
        "a.step", "a.igs", "a.brep", "a.usda", "a.usdc", "a.usdz", "a.stl", "a.3mf", "a.glb",
        "a.gltf",
    ] {
        sentence(name, "nothing of the kind");
    }
    assert_eq!(sentence("a.txt", "hello"), "This isn't a 3D file Overterm can read.");
}

// Any of them.

/// Fixed numbers that look random: a run is the run before it.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }
}

/// `data` damaged the way disks, networks and people do it.
fn damaged(data: &[u8], random: &mut Random) -> Vec<u8> {
    let mut data = data.to_vec();
    for _ in 0..=random.below(4) {
        let at = random.below(data.len());
        match random.below(8) {
            // A byte that is another.
            0..=2 => data[at] = random.next() as u8,
            3 => data[at] ^= 1 << random.below(8),
            // A number at the end of what it can be.
            4 => {
                let ends =
                    [0u32, 1, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF, 0x7FC0_0000, 0x7F80_0000];
                let value = ends[random.below(ends.len())].to_le_bytes();
                let end = (at + 4).min(data.len());
                data[at..end].copy_from_slice(&value[..end - at]);
            }
            // Digits that make another number, in text.
            5 => {
                if let Some(digit) = data[at..].iter_mut().find(|byte| byte.is_ascii_digit()) {
                    *digit = b"0123456789-.e"[random.below(13)];
                }
            }
            // A piece twice, or not at all.
            6 => {
                let end = (at + random.below(200)).min(data.len());
                let piece = data[at..end].to_vec();
                let to = random.below(data.len());
                data.splice(to..to, piece);
            }
            _ => {
                let end = (at + random.below(200)).min(data.len());
                if end - at < data.len() {
                    data.drain(at..end);
                }
            }
        }
    }
    if random.below(4) == 0 {
        data.truncate(random.below(data.len()));
    }
    data
}

/// Whether a triangle, a line or an instance names one that isn't there.
pub fn is_whole(model: &overterm_model3d::Model) -> bool {
    model.meshes.iter().all(|mesh| {
        let count = mesh.positions.len();
        let fits = |all: usize| all == 0 || all == count;
        mesh.indices.iter().chain(&mesh.edges).all(|index| (*index as usize) < count)
            && mesh.indices.len().is_multiple_of(3)
            && mesh.edges.len().is_multiple_of(2)
            && mesh.positions.iter().chain(&mesh.normals).flatten().all(|value| value.is_finite())
            && [mesh.normals.len(), mesh.uvs.len(), mesh.vertex_colors.len()].into_iter().all(fits)
            && mesh
                .texture
                .is_none_or(|texture| texture < model.textures.len() && !mesh.uvs.is_empty())
    }) && model.instances.iter().all(|instance| {
        instance.mesh < model.meshes.len()
            && instance.part < model.parts.len()
            && instance.transform.is_finite()
    })
}

/// Every fixture, damaged again and again: a model or a sentence, in good
/// time. A panic fails the run. `OVERTERM_MODEL3D_FUZZ` is how many of each,
/// `OVERTERM_MODEL3D_SEED` where they start, `OVERTERM_MODEL3D_FILES` a
/// folder whose files are damaged in place of the fixtures.
#[test]
fn nothing_damaged_panics_a_reader() {
    let asked = |name: &str| std::env::var(name).ok().and_then(|value| value.parse().ok());
    let rounds: usize = asked("OVERTERM_MODEL3D_FUZZ").unwrap_or(30);
    let seed = asked("OVERTERM_MODEL3D_SEED").unwrap_or(7) as u64;
    let own = tempfile::tempdir().unwrap();
    let folder = std::env::var_os("OVERTERM_MODEL3D_FILES").map_or_else(
        || {
            fixtures::write(own.path());
            own.path().to_path_buf()
        },
        Into::into,
    );
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| {
            let extension = file.extension().and_then(|extension| extension.to_str());
            extension.is_some_and(|extension| Format::of_extension(extension).is_some())
        })
        .collect();
    files.sort();
    assert!(!files.is_empty());
    // Small ones: what is checked is that they hold, whatever is damaged.
    let limits = Limits {
        triangles: 200_000,
        vertices: 400_000,
        unpacked_bytes: 16 << 20,
        ..Limits::default()
    };
    let mut slowest = (Duration::ZERO, String::new());
    let mut read = 0;
    for (number, file) in files.iter().enumerate() {
        let name = file.file_name().unwrap().to_str().unwrap();
        let siblings = Folder::of(file).unwrap();
        let data = std::fs::read(file).unwrap();
        for round in 0..rounds {
            let mut random = Random(seed ^ (number as u64) << 48 ^ (round as u64) << 8);
            let bent = damaged(&data, &mut random);
            let started = Instant::now();
            let result = std::panic::catch_unwind(|| read_with(name, &bent, &siblings, &limits));
            let result = result.unwrap_or_else(|_| panic!("{name}, round {round} of seed {seed}"));
            if let Ok(model) = result {
                read += 1;
                assert!(is_whole(&model), "{name}, round {round} of seed {seed}");
            }
            if started.elapsed() > slowest.0 {
                slowest = (started.elapsed(), format!("{name}, round {round}"));
            }
        }
    }
    let all = files.len() * rounds;
    println!("{read} of {all} read; the slowest took {:?}: {}", slowest.0, slowest.1);
    assert!(slowest.0 < Duration::from_secs(20), "{slowest:?}");
}
