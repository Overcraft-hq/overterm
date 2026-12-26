//! 3D files the tests make for themselves, one of every format: small boxes
//! whose sizes, colours and places are known. The Swift app's own fixtures,
//! byte for byte but for how zips are packed, so that both say the same of
//! them.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

type Point = [f32; 3];
type Triangle = [u32; 3];

const BOX: [Triangle; 12] = [
    [0, 2, 3],
    [0, 3, 1],
    [4, 5, 7],
    [4, 7, 6],
    [0, 1, 5],
    [0, 5, 4],
    [2, 6, 7],
    [2, 7, 3],
    [0, 4, 6],
    [0, 6, 2],
    [1, 3, 7],
    [1, 7, 5],
];

/// A box's eight corners; [`BOX`] is its triangles, facing out.
fn corners(size: Point, at: Point) -> [Point; 8] {
    std::array::from_fn(|corner| {
        std::array::from_fn(|axis| {
            at[axis] + if corner >> axis & 1 == 1 { size[axis] } else { 0.0 }
        })
    })
}

fn triangles(boxes: &[(Point, Point)]) -> Vec<[Point; 3]> {
    boxes
        .iter()
        .flat_map(|(size, at)| {
            let points = corners(*size, *at);
            BOX.map(|corners| corners.map(|corner| points[corner as usize]))
        })
        .collect()
}

fn put(data: &mut Vec<u8>, point: Point) {
    point.iter().for_each(|part| data.extend(part.to_le_bytes()));
}

// STL.

fn stl_of(triangles: &[[Point; 3]]) -> Vec<u8> {
    let mut data = vec![0; 80];
    data.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        data.extend([0; 12]);
        triangle.iter().for_each(|point| put(&mut data, *point));
        data.extend([0; 2]);
    }
    data
}

/// Two boxes apart: 24 triangles, two bodies, 60 × 20 × 30.
pub fn binary_stl() -> Vec<u8> {
    stl_of(&triangles(&[([20., 20., 30.], [0.; 3]), ([20., 20., 10.], [40., 0., 0.])]))
}

pub fn ascii_stl() -> String {
    let mut text = "solid bracket\n".to_string();
    for triangle in triangles(&[([40., 25., 10.], [0.; 3])]) {
        text += "  facet normal 0 0 0\n    outer loop\n";
        for [x, y, z] in triangle {
            writeln!(text, "      vertex {x:?} {y:?} {z:?}").unwrap();
        }
        text += "    endloop\n  endfacet\n";
    }
    text + "endsolid bracket\n"
}

/// A bumpy ring of about so many triangles: a scan's worth, for timing.
pub fn large_stl(count: usize) -> Vec<u8> {
    let around = (count as f64 / 2.0 * 2.5).sqrt() as usize;
    let tube = (count / 2 / around).max(3);
    let point = |i: usize, j: usize| -> Point {
        let turn = |at: usize, of: usize| (at % of) as f32 / of as f32 * std::f32::consts::TAU;
        let (a, b) = (turn(i, around), turn(j, tube));
        let bump = 1.0 + 0.12 * (a * 12.0).sin() * (b * 5.0).cos();
        let radius = 60.0 + 22.0 * bump * b.cos();
        [radius * a.cos(), radius * a.sin(), 22.0 * bump * b.sin()]
    };
    let count = around * tube * 2;
    let mut data = Vec::with_capacity(84 + count * 50);
    data.extend([0; 80]);
    data.extend((count as u32).to_le_bytes());
    for i in 0..around {
        for j in 0..tube {
            let [a, b, c, d] = [point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)];
            for triangle in [[a, b, c], [a, c, d]] {
                data.extend([0; 12]);
                triangle.iter().for_each(|point| put(&mut data, *point));
                data.extend([0; 2]);
            }
        }
    }
    data
}

// OBJ and PLY.

/// Two groups: a red one, and one with the picture `checks.png`. Y up.
pub fn obj() -> String {
    let left = corners([10.; 3], [0.; 3]);
    let right = corners([10., 20., 10.], [15., 0., 0.]);
    let mut text = "# made by the tests\nmtllib paint.mtl\n".to_string();
    for [x, y, z] in left.iter().chain(&right) {
        writeln!(text, "v {x:?} {y:?} {z:?}").unwrap();
    }
    text += "vt 0 0\nvt 1 0\nvt 1 1\ng Base\nusemtl red\n";
    for [a, b, c] in BOX {
        writeln!(text, "f {} {} {}", a + 1, b + 1, c + 1).unwrap();
    }
    text += "g Tower\nusemtl checks\n";
    for [a, b, c] in BOX {
        writeln!(text, "f {}/1 {}/2 {}/3", a + 9, b + 9, c + 9).unwrap();
    }
    text
}

pub const MTL: &str = "newmtl red\nKd 0.8 0.1 0.1\nnewmtl checks\nKd 1 1 1\nmap_Kd checks.png\n";

/// A 32 × 32 picture of blue and white squares, eight across.
pub fn checks() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(32, 32, |x, y| {
        image::Rgb(if (x / 4 + y / 4).is_multiple_of(2) { [30, 90, 200] } else { [255; 3] })
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

pub fn ply(is_binary: bool) -> Vec<u8> {
    let kind = if is_binary { "binary_little_endian" } else { "ascii" };
    let mut data = format!(
        "ply\nformat {kind} 1.0\ncomment made by the tests\nelement vertex 8\n\
         property float x\nproperty float y\nproperty float z\n\
         property uchar red\nproperty uchar green\nproperty uchar blue\n\
         element face 12\nproperty list uchar int vertex_indices\nend_header\n"
    )
    .into_bytes();
    for point in corners([30.; 3], [0.; 3]) {
        let [red, green, blue] = point.map(|part| (part * 8.0) as u8);
        if is_binary {
            put(&mut data, point);
            data.extend([red, green, blue]);
        } else {
            let [x, y, z] = point;
            data.extend(format!("{x:?} {y:?} {z:?} {red} {green} {blue}\n").into_bytes());
        }
    }
    for corners in BOX {
        if is_binary {
            data.push(3);
            corners.iter().for_each(|corner| data.extend(corner.to_le_bytes()));
        } else {
            let [a, b, c] = corners;
            data.extend(format!("3 {a} {b} {c}\n").into_bytes());
        }
    }
    data
}

// 3MF.

pub fn mesh_xml(size: Point, attributes: impl Fn(usize) -> &'static str) -> String {
    mesh_of(&corners(size, [0.; 3]), &BOX, attributes)
}

fn mesh_of(
    points: &[Point],
    triangles: &[Triangle],
    attributes: impl Fn(usize) -> &'static str,
) -> String {
    let mut text = "<mesh><vertices>".to_string();
    for [x, y, z] in points {
        write!(text, r#"<vertex x="{x:?}" y="{y:?}" z="{z:?}"/>"#).unwrap();
    }
    text += "</vertices><triangles>";
    for (number, [a, b, c]) in triangles.iter().enumerate() {
        let more = attributes(number);
        write!(text, r#"<triangle v1="{a}" v2="{b}" v3="{c}"{more}/>"#).unwrap();
    }
    text + "</triangles></mesh>"
}

pub const MODEL_OPEN: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    r#"<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" "#,
    r#"xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02" "#,
    r#"xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06">"#
);
const RELS: &str = concat!(
    r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    r#"<Relationship Target="/3D/3dmodel.model" Id="rel0" "#,
    r#"Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#
);

pub fn three_mf_of(model: &str, others: &[(&str, &str)]) -> Vec<u8> {
    let mut files = vec![("_rels/.rels", RELS.as_bytes()), ("3D/3dmodel.model", model.as_bytes())];
    files.extend(others.iter().map(|(name, text)| (*name, text.as_bytes())));
    zip(&files, false)
}

/// A base with a green top (a colour group), and an assembly of two red pegs
/// (base materials) stood on it.
pub fn three_mf() -> Vec<u8> {
    let green = |number| if matches!(number, 2 | 3) { r#" pid="2" p1="0""# } else { "" };
    let base = mesh_xml([60., 40., 8.], green);
    let peg = mesh_xml([8., 8., 20.], |_| "");
    let model = format!(
        r##"{MODEL_OPEN}<resources>
<basematerials id="1"><base name="Red" displaycolor="#D02020FF"/><base name="Blue" displaycolor="#2050D0"/></basematerials>
<m:colorgroup id="2"><m:color color="#20A040FF"/></m:colorgroup>
<object id="3" name="Base" type="model" pid="1" pindex="1">{base}</object>
<object id="4" name="Peg" type="model" pid="1" pindex="0">{peg}</object>
<object id="5" name="Pegs" type="model"><components><component objectid="4" transform="1 0 0 0 1 0 0 0 1 10 16 8"/><component objectid="4" transform="1 0 0 0 1 0 0 0 1 42 16 8"/></components></object>
</resources><build><item objectid="3"/><item objectid="5"/></build></model>"##
    );
    three_mf_of(&model, &[])
}

/// As Bambu Studio and OrcaSlicer save a project: the object's meshes in a
/// file of their own, names and filaments in settings beside it, and a
/// modifier that is not part of the model.
pub fn bambu_3mf() -> Vec<u8> {
    let model = format!(
        r#"{MODEL_OPEN}<resources><object id="8" type="model"><components>
<component p:path="/3D/Objects/object_1.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
<component p:path="/3D/Objects/object_1.model" objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 10"/>
<component p:path="/3D/Objects/object_1.model" objectid="3" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
</components></object></resources><build><item objectid="8" transform="1 0 0 0 1 0 0 0 1 100 100 0"/></build></model>"#
    );
    let [foot, shade, infill] =
        [[30., 30., 10.], [30., 30., 5.], [90.; 3]].map(|size| mesh_xml(size, |_| ""));
    let objects = format!(
        r#"{MODEL_OPEN}<resources><object id="1" type="model">{foot}</object><object id="2" type="model">{shade}</object><object id="3" type="model">{infill}</object></resources><build/></model>"#
    );
    three_mf_of(
        &model,
        &[
            ("3D/Objects/object_1.model", &objects),
            (
                "Metadata/model_settings.config",
                r#"<?xml version="1.0"?><config><object id="8"><metadata key="name" value="Lamp"/><metadata key="extruder" value="1"/>
<part id="1" subtype="normal_part"><metadata key="name" value="Foot"/><metadata key="extruder" value="1"/></part>
<part id="2" subtype="normal_part"><metadata key="name" value="Shade"/><metadata key="extruder" value="2"/></part>
<part id="3" subtype="modifier_part"><metadata key="name" value="Infill"/></part></object></config>"#,
            ),
            (
                "Metadata/project_settings.config",
                r##"{"filament_colour": ["#F08020", "#40C0E0"]}"##,
            ),
        ],
    )
}

/// As PrusaSlicer does: one mesh, its parts runs of its triangles.
pub fn prusa_3mf() -> Vec<u8> {
    let mut points = corners([20., 20., 10.], [0.; 3]).to_vec();
    points.extend(corners([20., 20., 5.], [0., 0., 10.]));
    let mut triangles = BOX.to_vec();
    triangles.extend(BOX.map(|corners| corners.map(|corner| corner + 8)));
    let mesh = mesh_of(&points, &triangles, |_| "");
    let model = format!(
        r#"{MODEL_OPEN}<resources><object id="1" type="model">{mesh}</object></resources><build><item objectid="1"/></build></model>"#
    );
    three_mf_of(
        &model,
        &[
            (
                "Metadata/Slic3r_PE_model.config",
                r#"<?xml version="1.0"?><config><object id="1"><metadata type="object" key="name" value="Tag"/><volume firstid="0" lastid="11"><metadata type="volume" key="name" value="Plate"/><metadata type="volume" key="extruder" value="1"/></volume><volume firstid="12" lastid="23"><metadata type="volume" key="name" value="Letters"/><metadata type="volume" key="extruder" value="2"/></volume></object></config>"#,
            ),
            (
                "Metadata/Slic3r_PE.config",
                "; extruder_colour = \"\";#00FF00\n; filament_colour = #FF0000;#0000FF\n",
            ),
        ],
    )
}

// A zip.

pub fn zip(files: &[(&str, &[u8])], is_stored: bool) -> Vec<u8> {
    let mut data = Vec::new();
    let mut directory = Vec::new();
    for (name, content) in files {
        let packed = match is_stored {
            true => content.to_vec(),
            false => miniz_oxide::deflate::compress_to_vec(content, 6),
        };
        let start = data.len() as u32;
        let mut head = Vec::new();
        for value in [20u16, 0, if is_stored { 0 } else { 8 }, 0, 0] {
            head.extend(value.to_le_bytes());
        }
        for value in [crc32(content), packed.len() as u32, content.len() as u32] {
            head.extend(value.to_le_bytes());
        }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0; 2]);
        data.extend(0x0403_4B50u32.to_le_bytes());
        data.extend(&head);
        data.extend(name.as_bytes());
        data.extend(packed);
        directory.extend(0x0201_4B50u32.to_le_bytes());
        directory.extend(20u16.to_le_bytes());
        directory.extend(&head);
        directory.extend([0; 10]);
        directory.extend(start.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = data.len() as u32;
    let count = (files.len() as u16).to_le_bytes();
    data.extend(&directory);
    data.extend(0x0605_4B50u32.to_le_bytes());
    data.extend([0; 4]);
    data.extend(count);
    data.extend(count);
    data.extend((directory.len() as u32).to_le_bytes());
    data.extend(start.to_le_bytes());
    data.extend([0; 2]);
    data
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 }
        })
    })
}

// glTF.

/// A box's points, then its triangles.
pub fn gltf_buffer() -> Vec<u8> {
    let mut data = Vec::new();
    corners([1.; 3], [-0.5; 3]).iter().for_each(|point| put(&mut data, *point));
    BOX.iter().flatten().for_each(|corner| data.extend((*corner as u16).to_le_bytes()));
    data
}

/// A table: a flattened wooden box over four of one mesh as legs. Metres, Y
/// up. `buffer` is the `uri`; none for a `.glb`'s own.
pub fn gltf(buffer: Option<&str>) -> String {
    let legs = ["-0.5,0.35,-0.3", "0.5,0.35,-0.3", "-0.5,0.35,0.3", "0.5,0.35,0.3"].map(|at| {
        format!(r#"{{"name":"Leg","mesh":1,"translation":[{at}],"scale":[0.06,0.7,0.06]}}"#)
    });
    let legs = legs.join(",");
    let uri = buffer.map(|name| format!(r#""uri":"{name}","#)).unwrap_or_default();
    format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"name":"Table","children":[1,2,3,4,5]}},{{"name":"Top","mesh":0,"translation":[0,0.73,0],"scale":[1.2,0.06,0.8]}},{legs}],
"materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[0.45,0.2,0.07,1]}}}},{{"pbrMetallicRoughness":{{"baseColorFactor":[0.02,0.02,0.03,1]}}}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1,"material":0}}]}},{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1,"material":1}}]}}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":8,"type":"VEC3"}},{{"bufferView":1,"componentType":5123,"count":36,"type":"SCALAR"}}],
"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":96}},{{"buffer":0,"byteOffset":96,"byteLength":72}}],
"buffers":[{{{uri}"byteLength":168}}]}}"#
    )
}

pub fn glb_of(json: &str, mut buffer: Vec<u8>) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    json.resize(json.len().next_multiple_of(4), b' ');
    buffer.resize(buffer.len().next_multiple_of(4), 0);
    let mut data = b"glTF".to_vec();
    let all = 12 + 8 + json.len() + 8 + buffer.len();
    for value in [2, all as u32, json.len() as u32] {
        data.extend(value.to_le_bytes());
    }
    data.extend(b"JSON");
    data.extend(json);
    data.extend((buffer.len() as u32).to_le_bytes());
    data.extend(b"BIN\0");
    data.extend(buffer);
    data
}

pub fn glb() -> Vec<u8> {
    glb_of(&gltf(None), gltf_buffer())
}

// USD.

/// A cube on a plate, in centimetres, Z up.
pub const USDA: &str = r#"#usda 1.0
(
    defaultPrim = "Stand"
    metersPerUnit = 0.01
    upAxis = "Z"
)

def Xform "Stand"
{
    def Mesh "Plate"
    {
        int[] faceVertexCounts = [4, 4, 4, 4, 4, 4]
        int[] faceVertexIndices = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5]
        point3f[] points = [(0, 0, 0), (40, 0, 0), (0, 30, 0), (40, 30, 0), (0, 0, 4), (40, 0, 4), (0, 30, 4), (40, 30, 4)]
        color3f[] primvars:displayColor = [(0.1, 0.3, 0.8)]
        uniform token subdivisionScheme = "none"
    }

    def Mesh "Block"
    {
        int[] faceVertexCounts = [4, 4, 4, 4, 4, 4]
        int[] faceVertexIndices = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5]
        point3f[] points = [(0, 0, 0), (10, 0, 0), (0, 10, 0), (10, 10, 0), (0, 0, 16), (10, 0, 16), (0, 10, 16), (10, 10, 16)]
        color3f[] primvars:displayColor = [(0.9, 0.6, 0.1)]
        uniform token subdivisionScheme = "none"
        double3 xformOp:translate = (15, 10, 4)
        uniform token[] xformOpOrder = ["xformOp:translate"]
    }
}"#;

/// A tree with one of most things a USD can say, as text and, by Pixar's
/// `usdcat` from that text, as bytes.
pub const USDA_SCENE: &str = include_str!("scene.usda");
pub const USDC_SCENE: &[u8] = include_bytes!("scene.usdc");

/// USD's own package: a zip of files stored as they are, each from a multiple
/// of 64 bytes. The name's length sets where the one file starts.
pub fn usdz() -> Vec<u8> {
    zip(&[(&format!("{}.usda", "s".repeat(29)), USDA.as_bytes())], true)
}

// STEP, IGES, BREP.

pub struct Solid {
    pub name: &'static str,
    pub size: [f64; 3],
    pub at: [f64; 3],
    pub color: [f64; 3],
}

const HOUSING: [Solid; 3] = [
    Solid { name: "Housing", size: [80., 50., 20.], at: [0.; 3], color: [0.25, 0.45, 0.7] },
    Solid { name: "Lid", size: [80., 50., 4.], at: [0., 0., 26.], color: [0.85, 0.85, 0.8] },
    Solid { name: "Post", size: [10., 10., 40.], at: [35., 20., 0.], color: [0.9, 0.35, 0.1] },
];

pub fn step() -> String {
    step_of(&HOUSING, false)
}

pub fn step_in_inches() -> String {
    let inch = Solid { name: "Inch", size: [2., 1., 0.5], at: [0.; 3], color: [1., 0., 0.] };
    step_of(&[inch], true)
}

/// A STEP file's entities, each numbered as it is added.
#[derive(Default)]
struct Step(Vec<String>);

impl Step {
    fn add(&mut self, entity: impl std::fmt::Display) -> String {
        let number = self.0.len() + 1;
        self.0.push(format!("#{number}={entity};"));
        format!("#{number}")
    }

    fn triple(&mut self, kind: &str, at: [f64; 3]) -> String {
        let [x, y, z] = at.map(|value| {
            if value == value.round() { format!("{value:.0}.") } else { format!("{value}") }
        });
        self.add(format_args!("{kind}('',({x},{y},{z}))"))
    }

    fn axes(&mut self, at: [f64; 3], z: [f64; 3], x: [f64; 3]) -> String {
        let at = self.triple("CARTESIAN_POINT", at);
        let [z, x] = [z, x].map(|way| self.triple("DIRECTION", way));
        self.add(format_args!("AXIS2_PLACEMENT_3D('',{at},{z},{x})"))
    }
}

/// AP214, one product a solid: each a box of planes, named and coloured.
fn step_of(solids: &[Solid], in_inches: bool) -> String {
    let mut step = Step::default();
    let application =
        step.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')");
    step.add(format_args!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,{application})"
    ));
    let context = step.add(format_args!("PRODUCT_CONTEXT('',{application},'mechanical')"));
    let design = step
        .add(format_args!("PRODUCT_DEFINITION_CONTEXT('part definition',{application},'design')"));
    let millimeter = step.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let mut length = millimeter.clone();
    if in_inches {
        let measure =
            step.add(format_args!("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),{millimeter})"));
        let size = step.add("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)");
        length = step.add(format_args!(
            "(CONVERSION_BASED_UNIT('INCH',{measure})LENGTH_UNIT()NAMED_UNIT({size}))"
        ));
    }
    let radian = step.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let steradian = step.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let precision = step.add(format_args!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),{length},'distance_accuracy_value','')"
    ));
    let space = step.add(format_args!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT(({precision}))GLOBAL_UNIT_ASSIGNED_CONTEXT(({length},{radian},{steradian}))REPRESENTATION_CONTEXT('Context','3D'))"
    ));
    let mut styled = Vec::new();
    for solid in solids {
        let corners: [[f64; 3]; 8] = std::array::from_fn(|corner| {
            std::array::from_fn(|axis| {
                solid.at[axis] + if corner >> axis & 1 == 1 { solid.size[axis] } else { 0.0 }
            })
        });
        let vertices = corners.map(|corner| {
            let point = step.triple("CARTESIAN_POINT", corner);
            step.add(format_args!("VERTEX_POINT('',{point})"))
        });
        let mut edges = std::collections::HashMap::new();
        let mut edge = |step: &mut Step, from: usize, to: usize| {
            let (low, high) = (from.min(to), from.max(to));
            let curve = edges.entry((low, high)).or_insert_with(|| {
                let way: [f64; 3] =
                    std::array::from_fn(|axis| corners[high][axis] - corners[low][axis]);
                let length = way.iter().map(|part| part * part).sum::<f64>().sqrt();
                let way = step.triple("DIRECTION", way.map(|part| part / length));
                let vector = step.add(format_args!("VECTOR('',{way},1.)"));
                let start = step.triple("CARTESIAN_POINT", corners[low]);
                let line = step.add(format_args!("LINE('',{start},{vector})"));
                step.add(format_args!(
                    "EDGE_CURVE('',{},{},{line},.T.)",
                    vertices[low], vertices[high]
                ))
            });
            let along = if from < to { "T" } else { "F" };
            step.add(format_args!("ORIENTED_EDGE('',*,*,{curve},.{along}.)"))
        };
        // Each face's corners, seen from outside.
        let faces: [([usize; 4], [f64; 3]); 6] = [
            ([0, 2, 3, 1], [0., 0., -1.]),
            ([4, 5, 7, 6], [0., 0., 1.]),
            ([0, 1, 5, 4], [0., -1., 0.]),
            ([2, 6, 7, 3], [0., 1., 0.]),
            ([0, 4, 6, 2], [-1., 0., 0.]),
            ([1, 3, 7, 5], [1., 0., 0.]),
        ];
        let sides = faces.map(|(ring, normal)| {
            let ring4: [String; 4] =
                std::array::from_fn(|at| edge(&mut step, ring[at], ring[(at + 1) % 4]));
            let ends = step.add(format_args!("EDGE_LOOP('',({}))", ring4.join(",")));
            let bound = step.add(format_args!("FACE_OUTER_BOUND('',{ends},.T.)"));
            let x = if normal[0] == 0.0 { [1., 0., 0.] } else { [0., 1., 0.] };
            let axes = step.axes(corners[ring[0]], normal, x);
            let plane = step.add(format_args!("PLANE('',{axes})"));
            step.add(format_args!("ADVANCED_FACE('',({bound}),{plane},.T.)"))
        });
        let name = solid.name;
        let shell = step.add(format_args!("CLOSED_SHELL('',({}))", sides.join(",")));
        let body = step.add(format_args!("MANIFOLD_SOLID_BREP('{name}',{shell})"));
        let axes = step.axes([0.; 3], [0., 0., 1.], [1., 0., 0.]);
        let shape = step.add(format_args!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('{name}',({axes},{body}),{space})"
        ));
        let product = step.add(format_args!("PRODUCT('{name}','{name}','',({context}))"));
        step.add(format_args!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,({product}))"));
        let formation = step.add(format_args!("PRODUCT_DEFINITION_FORMATION('','',{product})"));
        let definition =
            step.add(format_args!("PRODUCT_DEFINITION('design','',{formation},{design})"));
        let whole = step.add(format_args!("PRODUCT_DEFINITION_SHAPE('','',{definition})"));
        step.add(format_args!("SHAPE_DEFINITION_REPRESENTATION({whole},{shape})"));
        let [red, green, blue] = solid.color;
        let mut style = step.add(format_args!("COLOUR_RGB('',{red:?},{green:?},{blue:?})"));
        for (before, after) in [
            ("FILL_AREA_STYLE_COLOUR('',", ")"),
            ("FILL_AREA_STYLE('',(", "))"),
            ("SURFACE_STYLE_FILL_AREA(", ")"),
            ("SURFACE_SIDE_STYLE('',(", "))"),
            ("SURFACE_STYLE_USAGE(.BOTH.,", ")"),
            ("PRESENTATION_STYLE_ASSIGNMENT((", "))"),
        ] {
            style = step.add(format_args!("{before}{style}{after}"));
        }
        styled.push(step.add(format_args!("STYLED_ITEM('color',({style}),{body})")));
    }
    step.add(format_args!(
        "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),{space})",
        styled.join(",")
    ));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('made by the tests'),'2;1');\n\
         FILE_NAME('box.step','2026-01-01T00:00:00',(''),(''),'','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\n\
         ENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n",
        step.0.join("\n")
    )
}

/// Six ruled surfaces (118), each between two lines (110): a box's sides as
/// an old surface modeller wrote them.
pub fn iges() -> String {
    let points = corners([30., 20., 10.], [0.; 3]);
    let mut iges = Iges::default();
    for [a, b, c, d] in
        [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 4, 5], [2, 3, 6, 7], [0, 2, 4, 6], [1, 3, 5, 7]]
    {
        let [from, to] = [[a, b], [c, d]].map(|ends: [usize; 2]| {
            let values = ends.iter().flat_map(|end| points[*end]);
            iges.add(110, values.map(|value| format!("{value:?}")).collect::<Vec<_>>().join(","))
        });
        iges.add(118, format!("{from},{to},0,0"));
    }
    iges.text()
}

/// OpenCASCADE's own text: one square of a plane, 20 × 10.
pub const BREP: &str = "DBRep_DrawableShape

CASCADE Topology V1, (c) Matra-Datavision
Locations 0
Curve2ds 0
Curves 4
1 0 0 0 1 0 0
1 20 0 0 0 1 0
1 0 10 0 1 0 0
1 0 0 0 0 1 0
Polygon3D 0
PolygonOnTriangulations 0
Surfaces 1
1 0 0 0 0 0 1 1 0 0 0 1 0
Triangulations 0

TShapes 10
Ve
1e-07
0 0 0
0 0

0101101
*
Ve
1e-07
20 0 0
0 0

0101101
*
Ed
 1e-07 1 1 0
1  1 0 0 20
0

0101000
+10 0 -9 0 *
Ve
1e-07
20 10 0
0 0

0101101
*
Ed
 1e-07 1 1 0
1  2 0 0 10
0

0101000
+9 0 -7 0 *
Ve
1e-07
0 10 0
0 0

0101101
*
Ed
 1e-07 1 1 0
1  3 0 0 20
0

0101000
+5 0 -7 0 *
Ed
 1e-07 1 1 0
1  4 0 0 10
0

0101000
+10 0 -5 0 *
Wi

0101000
+8 0 +6 0 -4 0 -3 0 *
Fa
0  1e-07 1 0

0111000
+2 0 *

+1 0 
";

// Curved ones, which the Swift app's tests don't have.

/// A cylinder, a cone's stump, a ball, a ring, and a bowl of a spline surface
/// with a round hole in it, side by side in one shape of no product.
/// The tests say how large each one's surface is.
pub fn curved_step() -> String {
    let mut step = Step::default();
    let millimeter = step.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let radian = step.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let space = step.add(format_args!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT(({millimeter},{radian}))REPRESENTATION_CONTEXT('Context','3D'))"
    ));
    let z = [0., 0., 1.];
    let x = [1., 0., 0.];
    let mut items = Vec::new();

    // Turned solids: a bottom, a top and a side cut open along a seam.
    for (at, low, high, height) in [([0.; 3], 10.0, 10.0, 20.0), ([30., 0., 0.], 10.0, 5.0, 10.0)] {
        let [x0, y0, z0]: [f64; 3] = at;
        let mut rims = Vec::new();
        for (r, up) in [(low, 0.0), (high, height)] {
            let point = step.triple("CARTESIAN_POINT", [x0 + r, y0, z0 + up]);
            let vertex = step.add(format_args!("VERTEX_POINT('',{point})"));
            let axes = step.axes([x0, y0, z0 + up], z, x);
            let circle = step.add(format_args!("CIRCLE('',{axes},{r:?})"));
            let edge = step.add(format_args!("EDGE_CURVE('',{vertex},{vertex},{circle},.T.)"));
            rims.push((vertex, edge, axes, point));
        }
        let way: [f64; 3] = [high - low, 0.0, height];
        let length = way[0].hypot(way[2]);
        let way = step.triple("DIRECTION", way.map(|part| part / length));
        let vector = step.add(format_args!("VECTOR('',{way},1.)"));
        let line = step.add(format_args!("LINE('',{},{vector})", rims[0].3));
        let seam = step.add(format_args!("EDGE_CURVE('',{},{},{line},.T.)", rims[0].0, rims[1].0));
        let surface = if low == high {
            step.add(format_args!("CYLINDRICAL_SURFACE('',{},{low:?})", rims[0].2))
        } else {
            // Its angle is the one it opens by going up: down, then, turned
            // over.
            let axes = step.axes([x0, y0, z0 + height], [0., 0., -1.], x);
            let angle = ((low - high) / height).atan();
            step.add(format_args!("CONICAL_SURFACE('',{axes},{high:?},{angle:?})"))
        };
        let mut face = |edges: &[(&str, char)], surface: &str, same: char| {
            let edges: Vec<String> = edges
                .iter()
                .map(|(edge, along)| {
                    step.add(format_args!("ORIENTED_EDGE('',*,*,{edge},.{along}.)"))
                })
                .collect();
            let ends = step.add(format_args!("EDGE_LOOP('',({}))", edges.join(",")));
            let bound = step.add(format_args!("FACE_BOUND('',{ends},.T.)"));
            step.add(format_args!("ADVANCED_FACE('',({bound}),{surface},.{same}.)"))
        };
        let side = face(
            &[(&rims[0].1, 'T'), (&seam, 'T'), (&rims[1].1, 'F'), (&seam, 'F')],
            &surface,
            'T',
        );
        let mut faces = vec![side];
        for ((_, edge, axes, _), is_top) in rims.iter().zip([false, true]) {
            let plane = step.add(format_args!("PLANE('',{axes})"));
            let along = if is_top { 'T' } else { 'F' };
            let oriented = step.add(format_args!("ORIENTED_EDGE('',*,*,{edge},.{along}.)"));
            let ends = step.add(format_args!("EDGE_LOOP('',({oriented}))"));
            let bound = step.add(format_args!("FACE_BOUND('',{ends},.T.)"));
            faces.push(step.add(format_args!("ADVANCED_FACE('',({bound}),{plane},.{along}.)")));
        }
        let shell = step.add(format_args!("CLOSED_SHELL('',({}))", faces.join(",")));
        items.push(step.add(format_args!("MANIFOLD_SOLID_BREP('Turned',{shell})")));
    }

    // Whole ones, whose only outline is a point.
    for (at, surface, on) in [
        ([60., 0., 5.], "SPHERICAL_SURFACE('',{},5.)", [0., 0., -5.]),
        ([90., 0., 3.], "TOROIDAL_SURFACE('',{},10.,3.)", [13., 0., 0.]),
    ] {
        let axes = step.axes(at, z, x);
        let surface = step.add(surface.replace("{}", &axes));
        let on = std::array::from_fn(|axis| at[axis] + on[axis]);
        let point = step.triple("CARTESIAN_POINT", on);
        let vertex = step.add(format_args!("VERTEX_POINT('',{point})"));
        let ends = step.add(format_args!("VERTEX_LOOP('',{vertex})"));
        let bound = step.add(format_args!("FACE_BOUND('',{ends},.T.)"));
        let face = step.add(format_args!("ADVANCED_FACE('',({bound}),{surface},.T.)"));
        let shell = step.add(format_args!("CLOSED_SHELL('',({face}))"));
        items.push(step.add(format_args!("MANIFOLD_SOLID_BREP('Whole',{shell})")));
    }

    // x² + y² = 20z over a square of 20, and a hole of radius 5.
    let at = |x: f64, y: f64, z: f64| [120.0 + x, y, z];
    let bend = [(-10., 5.), (0., -5.), (10., 5.)];
    let rows: Vec<String> = bend
        .iter()
        .map(|(x, high)| {
            let row: Vec<String> = bend
                .iter()
                .map(|(y, more)| step.triple("CARTESIAN_POINT", at(*x, *y, high + more)))
                .collect();
            format!("({})", row.join(","))
        })
        .collect();
    let bowl = step.add(format_args!(
        "B_SPLINE_SURFACE_WITH_KNOTS('',2,2,({}),.UNSPECIFIED.,.F.,.F.,.F.,(3,3),(3,3),(0.,1.),(0.,1.),.UNSPECIFIED.)",
        rows.join(",")
    ));
    let ring = [(-10., -10.), (10., -10.), (10., 10.), (-10., 10.)];
    let vertices = ring.map(|(x, y)| {
        let point = step.triple("CARTESIAN_POINT", at(x, y, 10.));
        step.add(format_args!("VERTEX_POINT('',{point})"))
    });
    let edges: Vec<String> = (0..4)
        .map(|side| {
            let ((x0, y0), (x1, y1)) = (ring[side], ring[(side + 1) % 4]);
            let curve = [(x0, y0, 10.), ((x0 + x1) / 2., (y0 + y1) / 2., 0.), (x1, y1, 10.)]
                .map(|(x, y, z)| step.triple("CARTESIAN_POINT", at(x, y, z)));
            let curve = step.add(format_args!(
                "B_SPLINE_CURVE_WITH_KNOTS('',2,({}),.UNSPECIFIED.,.F.,.F.,(3,3),(0.,1.),.UNSPECIFIED.)",
                curve.join(",")
            ));
            let edge = step.add(format_args!(
                "EDGE_CURVE('',{},{},{curve},.T.)",
                vertices[side],
                vertices[(side + 1) % 4]
            ));
            step.add(format_args!("ORIENTED_EDGE('',*,*,{edge},.T.)"))
        })
        .collect();
    let outer = step.add(format_args!("EDGE_LOOP('',({}))", edges.join(",")));
    let outer = step.add(format_args!("FACE_OUTER_BOUND('',{outer},.T.)"));
    let axes = step.axes(at(0., 0., 1.25), z, x);
    let circle = step.add(format_args!("CIRCLE('',{axes},5.)"));
    let point = step.triple("CARTESIAN_POINT", at(5., 0., 1.25));
    let vertex = step.add(format_args!("VERTEX_POINT('',{point})"));
    let edge = step.add(format_args!("EDGE_CURVE('',{vertex},{vertex},{circle},.T.)"));
    let edge = step.add(format_args!("ORIENTED_EDGE('',*,*,{edge},.F.)"));
    let hole = step.add(format_args!("EDGE_LOOP('',({edge}))"));
    let hole = step.add(format_args!("FACE_BOUND('',{hole},.T.)"));
    let face = step.add(format_args!("ADVANCED_FACE('',({outer},{hole}),{bowl},.T.)"));
    let shell = step.add(format_args!("OPEN_SHELL('',({face}))"));
    let bowl = step.add(format_args!("SHELL_BASED_SURFACE_MODEL('Bowl',({shell}))"));

    let axes = step.axes([0.; 3], z, x);
    items.push(axes);
    step.add(format_args!("ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),{space})", items.join(",")));
    step.add(format_args!("MANIFOLD_SURFACE_SHAPE_REPRESENTATION('',({bowl}),{space})"));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n",
        step.0.join("\n")
    )
}

/// A round head, 5 in radius: a disc, and over it a ring's skin where the ring,
/// thicker than it is wide, goes through itself.
pub fn domed_step() -> String {
    let mut step = Step::default();
    let up = (400f64 - 13.0 * 13.0).sqrt();
    let point = step.triple("CARTESIAN_POINT", [5., 0., up]);
    let vertex = step.add(format_args!("VERTEX_POINT('',{point})"));
    let rim = step.axes([0., 0., up], [0., 0., 1.], [1., 0., 0.]);
    let circle = step.add(format_args!("CIRCLE('',{rim},5.)"));
    let edge = step.add(format_args!("EDGE_CURVE('',{vertex},{vertex},{circle},.T.)"));
    let ring = step.axes([0.; 3], [0., 0., 1.], [1., 0., 0.]);
    let faces = [
        (step.add(format_args!("PLANE('',{rim})")), 'F'),
        (step.add(format_args!("TOROIDAL_SURFACE('',{ring},8.,20.)")), 'T'),
    ]
    .map(|(surface, along)| {
        let edge = step.add(format_args!("ORIENTED_EDGE('',*,*,{edge},.{along}.)"));
        let ends = step.add(format_args!("EDGE_LOOP('',({edge}))"));
        let bound = step.add(format_args!("FACE_OUTER_BOUND('',{ends},.T.)"));
        step.add(format_args!("ADVANCED_FACE('',({bound}),{surface},.F.)"))
    });
    let shell = step.add(format_args!("CLOSED_SHELL('',({}))", faces.join(",")));
    let solid = step.add(format_args!("MANIFOLD_SOLID_BREP('Head',{shell})"));
    let millimeter = step.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let space = step.add(format_args!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT(({millimeter}))REPRESENTATION_CONTEXT('Context','3D'))"
    ));
    step.add(format_args!("ADVANCED_BREP_SHAPE_REPRESENTATION('',({solid},{ring}),{space})"));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{}\nENDSEC;\nEND-ISO-10303-21;\n",
        step.0.join("\n")
    )
}

/// The same bowl, all of it but its hole, as an old modeller trims it; a
/// quarter of a ring turned about an axis; and a wall raised from an arc.
pub fn curved_iges() -> String {
    let mut iges = Iges::default();
    // 128: both ways of degree 2, knots, weights, points, range.
    let bend = [(-10., 5.), (0., -5.), (10., 5.)];
    let points: Vec<String> = bend
        .iter()
        .flat_map(|(y, high)| {
            bend.iter().map(move |(x, more): &(f64, f64)| format!("{x:?},{y:?},{:?}", high + more))
        })
        .collect();
    let bowl = iges.add(
        128,
        format!(
            "2,2,2,2,0,0,1,0,0,0.,0.,0.,1.,1.,1.,0.,0.,0.,1.,1.,1.,{}{},0.,1.,0.,1.",
            "1.,".repeat(9),
            points.join(",")
        ),
    );
    let circle = iges.add(100, "1.25,0.,0.,5.,0.,5.,0.".into());
    let hole = iges.add(142, format!("1,{bowl},0,{circle},2"));
    iges.add(144, format!("{bowl},0,1,0,{hole}"));
    let axis = iges.add(110, "40.,0.,0.,40.,0.,1.".into());
    let side = iges.add(110, "50.,0.,0.,50.,0.,10.".into());
    iges.add(120, format!("{axis},{side},0.,1.5707963267948966"));
    let arc = iges.add(100, "0.,80.,0.,90.,0.,80.,10.".into());
    iges.add(122, format!("{arc},90.,0.,10."));
    iges.text()
}

/// An IGES file's entities.
#[derive(Default)]
struct Iges {
    directory: Vec<String>,
    parameters: Vec<String>,
}

impl Iges {
    fn line(text: &str, section: char, number: usize) -> String {
        format!("{text:<72}{section}{number:>7}")
    }

    fn add(&mut self, kind: u32, values: String) -> usize {
        let entry = self.directory.len() + 1;
        let start = self.parameters.len() + 1;
        // Lines of 64, broken after a comma.
        let mut text = format!("{kind},{values};");
        while !text.is_empty() {
            let end =
                if text.len() <= 64 { text.len() } else { text[..64].rfind(',').unwrap() + 1 };
            let rest = text.split_off(end);
            let number = self.parameters.len() + 1;
            self.parameters.push(format!("{text:<64}{entry:>8}P{number:>7}"));
            text = rest;
        }
        let lines = self.parameters.len() + 1 - start;
        let zeros = format!("{:>8}", 0);
        let first = format!("{kind:>8}{start:>8}{}00000000", zeros.repeat(6));
        let second = format!("{kind:>8}{zeros}{zeros}{lines:>8}{zeros}{:32}", "");
        self.directory.push(Self::line(&first, 'D', entry));
        self.directory.push(Self::line(&second, 'D', entry + 1));
        entry
    }

    fn text(self) -> String {
        let counts = [1, 2, self.directory.len(), self.parameters.len()];
        let end: String = "SGDP"
            .chars()
            .zip(counts)
            .map(|(section, count)| format!("{section}{count:>7}"))
            .collect();
        let global = "1H,,1H;,3Hbox,7Hbox.igs,5Htests,5Htests,32,38,6,308,15,3Hbox,1.,2,2HMM,1,";
        let mut lines = vec![
            Self::line("made by the tests", 'S', 1),
            Self::line(global, 'G', 1),
            Self::line("0.01,15H20260101.000000,1.E-06,100.,5Htests,5Htests,11,0,;", 'G', 2),
        ];
        lines.extend(self.directory);
        lines.extend(self.parameters);
        lines.push(Self::line(&end, 'T', 1));
        lines.join("\n") + "\n"
    }
}

/// A cylinder of radius 10 and height 20, moved by 5.
pub const CURVED_BREP: &str = "DBRep_DrawableShape

CASCADE Topology V1, (c) Matra-Datavision
Locations 1
1
              1               0               0               5 
              0               1               0               0 
              0               0               1               0 
Curve2ds 0
Curves 3
2 0 0 0 0 0 1 1 0 0 0 1 0 10
2 0 0 20 0 0 1 1 0 0 0 1 0 10
1 10 0 0 0 0 1
Polygon3D 0
PolygonOnTriangulations 0
Surfaces 3
2 0 0 0 0 0 1 1 0 0 0 1 0 10
1 0 0 0 0 0 1 1 0 0 0 1 0
1 0 0 20 0 0 1 1 0 0 0 1 0
Triangulations 0

TShapes 13
Ve
1e-07
10 0 0
0 0

0101101
*
Ve
1e-07
10 0 20
0 0

0101101
*
Ed
 1e-07 1 1 0
1  1 0 0 6.28318530717959
0

0101000
+13 0 -13 0 *
Ed
 1e-07 1 1 0
1  2 0 0 6.28318530717959
0

0101000
+12 0 -12 0 *
Ed
 1e-07 1 1 0
1  3 0 0 20
0

0101000
+13 0 -12 0 *
Wi

0101000
+11 0 +9 0 -10 0 -9 0 *
Fa
0  1e-07 1 0

0101000
+8 0 *
Wi

0101000
+11 0 *
Fa
0  1e-07 2 0

0101000
+6 0 *
Wi

0101000
+10 0 *
Fa
0  1e-07 3 0

0101000
+4 0 *
Sh

0101100
+7 0 -5 0 +3 0 *
So

0100000
+2 0 *

+1 1 
";

// All of them.

/// One of each by name, those beside others with them.
pub fn all() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("two-blocks.stl", binary_stl()),
        ("bracket.stl", ascii_stl().into()),
        ("pegs.3mf", three_mf()),
        ("lamp.3mf", bambu_3mf()),
        ("tag.3mf", prusa_3mf()),
        ("housing.step", step().into()),
        ("inch.stp", step_in_inches().into()),
        ("surfaces.igs", iges().into()),
        ("square.brep", BREP.into()),
        ("tower.obj", obj().into()),
        ("paint.mtl", MTL.into()),
        ("checks.png", checks()),
        ("colours.ply", ply(true)),
        ("colours-text.ply", ply(false)),
        ("table.gltf", gltf(Some("table.bin")).into()),
        ("table.bin", gltf_buffer()),
        ("table.glb", glb()),
        ("stand.usda", USDA.into()),
        ("stand.usdz", usdz()),
    ]
}

/// Those the Swift app has no like of.
pub fn more() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("curved.step", curved_step().into()),
        ("domed.step", domed_step().into()),
        ("curved.igs", curved_iges().into()),
        ("curved.brep", CURVED_BREP.into()),
        ("scene.usda", USDA_SCENE.into()),
        ("scene.usdc", USDC_SCENE.into()),
    ]
}

/// All of them, written into `folder`.
pub fn write(folder: &Path) -> Vec<PathBuf> {
    std::fs::create_dir_all(folder).unwrap();
    all()
        .into_iter()
        .chain(more())
        .map(|(name, data)| {
            let path = folder.join(name);
            std::fs::write(&path, data).unwrap();
            path
        })
        .collect()
}
