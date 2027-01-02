//! Every fixture of the Swift app's, and what that app's tests say of it.

use overterm_model3d::{Bounds, Color, Format, Limits, Model, Unit, Up};

use crate::fixtures::{self, zip};
use crate::{alone, on_disk, read_with};

#[track_caller]
fn check(model: &Model, size: [f32; 3], triangles: usize, parts: usize) {
    let found = model.bounds().expect("bounds").size();
    for axis in 0..3 {
        let off = (found[axis] - size[axis]).abs();
        assert!(off <= size[axis].max(1.0) * 1e-4, "{found:?}, not {size:?}");
    }
    assert_eq!((model.triangles(), model.parts.len()), (triangles, parts));
}

fn names(model: &Model) -> Vec<&str> {
    model.parts.iter().map(|part| part.name.as_str()).collect()
}

/// The colour an instance has in the end, red, green, blue.
fn color(model: &Model, instance: usize) -> [u8; 3] {
    let instance = &model.instances[instance];
    let mesh = &model.meshes[instance.mesh];
    let own = instance.color.or(mesh.color).or(mesh.triangle_colors.first().copied());
    let [red, green, blue, _] = own.expect("a colour").bytes();
    [red, green, blue]
}

// STL.

#[test]
fn a_binary_stl_is_its_triangles_and_its_separate_bodies() {
    let model = alone("a.stl", fixtures::binary_stl()).unwrap();
    check(&model, [60., 20., 30.], 24, 1);
    assert_eq!(model.shells, Some(2));
    assert_eq!(model.unit, None, "an STL says no unit");
    assert_eq!(model.up, Up::Z);
    assert_eq!(model.meshes[0].positions.len(), 16, "corners shared again");
    assert_eq!(model.meshes[0].edges.len(), 48, "each box's twelve edges, none of its diagonals");
}

#[test]
fn an_ascii_stl_reads_however_its_lines_run() {
    let text = fixtures::ascii_stl();
    for text in [text.clone(), text.replace('\n', " "), text.replace('\n', "\r\n").to_uppercase()] {
        check(&alone("a.stl", text).unwrap(), [40., 25., 10.], 12, 1);
    }
}

#[test]
fn a_binary_stl_that_starts_with_solid_is_binary() {
    let mut data = fixtures::binary_stl();
    data[..5].copy_from_slice(b"solid");
    check(&alone("a.stl", data).unwrap(), [60., 20., 30.], 24, 1);
}

// OBJ.

#[test]
fn an_obj_has_its_groups_materials_and_picture() {
    let folder = tempfile::tempdir().unwrap();
    fixtures::write(folder.path());
    let model = on_disk(&folder.path().join("tower.obj")).unwrap();
    check(&model, [25., 20., 10.], 24, 2);
    assert_eq!(names(&model), ["Base", "Tower"]);
    assert_eq!((model.unit, model.up), (None, Up::Y));
    assert_eq!(color(&model, 0), [204, 26, 26]);
    let tower = &model.meshes[model.instances[1].mesh];
    assert_eq!(tower.texture, Some(0));
    let [picture] = &model.textures[..] else { panic!("one picture") };
    assert_eq!((picture.width, picture.height), (32, 32));
    assert_eq!(picture.rgba[..4], [30, 90, 200, 255]);
    assert_eq!(model.notes, [""; 0]);
}

#[test]
fn an_objs_polygons_and_negative_numbers() {
    let pentagon = "v 0 0 0\nv 2 0 0\nv 3 2 0\nv 1 1 0\nv 0 2 0\nf -5 -4 -3 -2 -1\n";
    let model = alone("a.obj", pentagon).unwrap();
    assert_eq!(model.triangles(), 3, "a face of five, one corner inwards");
    let area: f32 = model.meshes[0]
        .corners()
        .iter()
        .map(|corners| {
            let [a, b, c] = corners.map(|corner| model.meshes[0].positions[corner as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0
        })
        .sum();
    assert_eq!(area, 3.5, "none of it outside its outline");
}

// PLY.

#[test]
fn a_ply_is_read_as_text_and_as_binary_with_its_colours() {
    for is_binary in [false, true] {
        let model = alone("a.ply", fixtures::ply(is_binary)).unwrap();
        check(&model, [30.; 3], 12, 1);
        assert_eq!(model.unit, None);
        let colors = &model.meshes[0].vertex_colors;
        assert_eq!(colors.len(), 8);
        assert_eq!(colors[7].bytes(), [240, 240, 240, 255]);
    }
}

// 3MF.

#[test]
fn a_3mfs_unit_places_parts_and_colours() {
    let model = alone("a.3mf", fixtures::three_mf()).unwrap();
    check(&model, [60., 40., 28.], 36, 3);
    assert_eq!((model.unit, model.up), (Some(Unit::Millimeter), Up::Z));
    assert_eq!(model.parts[0].name, "Base");
    let pegs = [([10., 16., 8.], [18., 24., 28.]), ([42., 16., 8.], [50., 24., 28.])];
    for (part, (min, max)) in model.parts[1..].iter().zip(pegs) {
        assert_eq!(part.bounds, Some(Bounds { min, max }));
        assert_eq!(part.triangles, 12);
    }
    let base = &model.meshes[model.instances[0].mesh];
    let is_green = |color: &&Color| color.bytes() == [0x20, 0xA0, 0x40, 0xFF];
    assert_eq!(base.triangle_colors.iter().filter(is_green).count(), 2, "its top");
    assert_eq!(color(&model, 0), [0x20, 0x50, 0xD0]);
    assert_eq!(color(&model, 1), [0xD0, 0x20, 0x20]);
}

#[test]
fn a_bambu_project_has_its_parts_named_coloured_and_no_modifier() {
    let model = alone("a.3mf", fixtures::bambu_3mf()).unwrap();
    check(&model, [30., 30., 15.], 24, 2);
    assert_eq!(names(&model), ["Lamp — Foot", "Lamp — Shade"]);
    assert_eq!(model.bounds().unwrap().min, [100., 100., 0.], "where the plate has it");
    assert_eq!(color(&model, 0), [0xF0, 0x80, 0x20]);
    assert_eq!(color(&model, 1), [0x40, 0xC0, 0xE0]);
    assert_eq!(model.notes, ["1 modifier, which isn't part of the model, isn't shown."]);
}

#[test]
fn a_prusa_projects_volumes_are_parts() {
    let model = alone("a.3mf", fixtures::prusa_3mf()).unwrap();
    check(&model, [20., 20., 15.], 24, 2);
    assert_eq!(names(&model), ["Plate", "Letters"]);
    // An extruder's own colour before its filament's.
    assert_eq!([color(&model, 0), color(&model, 1)], [[0xFF, 0, 0], [0, 0xFF, 0]]);
}

// glTF.

#[test]
fn a_gltf_is_its_scene_placed_and_coloured() {
    let folder = tempfile::tempdir().unwrap();
    fixtures::write(folder.path());
    let inline =
        format!("data:application/octet-stream;base64,{}", base64(&fixtures::gltf_buffer()));
    for model in [
        on_disk(&folder.path().join("table.gltf")).unwrap(),
        alone("a.glb", fixtures::glb()).unwrap(),
        alone("a.gltf", fixtures::gltf(Some(&inline))).unwrap(),
    ] {
        check(&model, [1.2, 0.76, 0.8], 60, 5);
        assert_eq!((model.unit, model.up), (Some(Unit::Meter), Up::Y));
        assert_eq!(names(&model), ["Top", "Leg", "Leg", "Leg", "Leg"]);
        // 0.45, 0.2, 0.07 of light.
        assert_eq!(color(&model, 0), [179, 124, 75]);
    }
}

fn base64(data: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for bytes in data.chunks(3) {
        let whole = bytes.iter().fold(0u32, |all, byte| all << 8 | u32::from(*byte));
        let whole = whole << (8 * (3 - bytes.len()));
        for digit in 0..4 {
            let is_there = digit <= bytes.len();
            let value = whole >> (18 - 6 * digit) & 63;
            out.push(if is_there { DIGITS[value as usize] as char } else { '=' });
        }
    }
    out
}

// USD.

#[test]
fn a_usds_tree_in_its_unit() {
    for (name, data) in [
        ("a.usda", fixtures::USDA.into()),
        ("a.usdz", fixtures::usdz()),
        ("a.usd", fixtures::USDA.into()),
    ] {
        let model = alone(name, data).unwrap();
        check(&model, [40., 30., 20.], 24, 2);
        assert_eq!((model.unit, model.up), (Some(Unit::Centimeter), Up::Z));
        assert_eq!(names(&model), ["Plate", "Block"]);
        let block = model.parts[1].bounds.unwrap();
        assert_eq!((block.min, block.max), ([15., 10., 4.], [25., 20., 20.]));
        // 0.9, 0.6, 0.1 of light.
        assert_eq!(color(&model, 1), [243, 203, 89]);
        assert_eq!(model.notes, [""; 0]);
    }
}

/// `USDA`'s prims, brought in in all the ways there are.
#[test]
fn a_usd_is_put_together_from_its_layers() {
    let folder = tempfile::tempdir().unwrap();
    let stand = folder.path().join("parts");
    std::fs::create_dir(&stand).unwrap();
    std::fs::write(stand.join("stand.usda"), fixtures::USDA).unwrap();
    std::fs::write(folder.path().join("over.usda"), OVER).unwrap();
    let file = folder.path().join("scene.usda");
    std::fs::write(&file, SCENE).unwrap();
    let model = on_disk(&file).unwrap();
    // The layer below's children first.
    assert_eq!(names(&model), ["Hook", "Plate", "Block", "Block", "Dot", "Dot", "Dot"]);
    let at = |part: usize| model.parts[part].bounds.unwrap().min;
    assert_eq!(at(1), [100., 0., 0.], "a reference, moved");
    assert_eq!(at(2), [115., 10., 4.]);
    assert_eq!(at(3), [0., 0., 50.], "one prim of a file, its own place over the file's");
    assert_eq!(color(&model, 3), [255, 0, 0], "of a class it inherits");
    assert_eq!(at(0), [0., 200., 0.], "the variant the layer below chooses");
    assert_eq!([at(4), at(5), at(6)], [[-1., -1., 299.], [9., -1., 299.], [19., -1., 299.]]);
    assert_eq!(model.notes, ["1 shape it hides isn't shown."]);
}

const SCENE: &str = r#"#usda 1.0
(
    subLayers = [@./over.usda@]
    metersPerUnit = 1
    upAxis = "Z"
)
class "Red"
{
    color3f[] primvars:displayColor = [(1, 0, 0)]
}
def Xform "World"
{
    def "A" (
        references = @parts/stand.usda@
    )
    {
        double3 xformOp:translate = (100, 0, 0)
        uniform token[] xformOpOrder = ["xformOp:translate"]
    }
    def "Block" (
        prepend references = @parts/stand.usda@</Stand/Block>
        inherits = </Red>
    )
    {
        double3 xformOp:translate = (0, 0, 50)
    }
    def Xform "Shapes" (
        prepend variantSets = "shape"
    )
    {
        variantSet "shape" = {
            "hook" {
                def Cube "Hook"
                {
                    double size = 2
                    double3 xformOp:translate = (1, 201, 1)
                    uniform token[] xformOpOrder = ["xformOp:translate"]
                }
            }
        }
    }
    def PointInstancer "Dots"
    {
        int[] protoIndices = [0, 0, 0]
        point3f[] positions = [(0, 0, 300), (10, 0, 300), (20, 0, 300)]
        rel prototypes = </World/Dots/Dot>
        def Cube "Dot"
        {
        }
    }
    def Cube "Away"
    {
        token visibility = "invisible"
    }
    def Cube "Helper"
    {
        uniform token purpose = "guide"
    }
    def Cube "Gone" (
        active = false
    )
    {
    }
}
"#;

/// Under the scene: used where the scene says nothing.
const OVER: &str = r#"#usda 1.0
over "World"
{
    over "Shapes" (
        variants = {
            string shape = "hook"
        }
    )
    {
    }
}
"#;

#[test]
fn a_usd_says_the_same_as_text_and_as_bytes() {
    let model = alone("a.usda", fixtures::USDA_SCENE).unwrap();
    assert_eq!(names(&model), ["Steps", "Strip", "Moving", "Block", "Bar", "Bar"]);
    assert_eq!((model.unit, model.up), (Some(Unit::Millimeter), Up::Z));
    let at = |part: usize| model.parts[part].bounds.unwrap();
    // A quarter turn about z, twice as high, then moved.
    assert_eq!((at(0).min, at(0).max), ([-20., 0., 0.], [10., 40., 8.]));
    assert_eq!(color(&model, 0), [243, 160, 89], "of its class's material");
    assert_eq!(at(2).min, [95., -5., 0.], "where it is first");
    assert_eq!((at(3).min, at(3).max), ([-10., 90., -10.], [10., 110., 10.]));
    assert_eq!((at(5).min, at(5).max), ([210., 0., 100.], [220., 45., 100.]));
    // A left-handed strip's triangles are turned round.
    let strip = &model.meshes[model.instances[1].mesh];
    assert_eq!(strip.indices[..3], [0, 2, 1]);
    assert_eq!(model.instances[4].mesh, model.instances[5].mesh, "one mesh in two places");
    assert_eq!(alone("a.usdc", fixtures::USDC_SCENE).unwrap(), model);
}

#[test]
fn a_usds_materials_and_pictures() {
    let text = r#"#usda 1.0
(defaultPrim = "Card")
def Mesh "Card" (prepend apiSchemas = ["MaterialBindingAPI"])
{
    int[] faceVertexCounts = [4, 4, 4]
    int[] faceVertexIndices = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
    point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1), (0, 0, 2), (1, 0, 2), (1, 1, 2), (0, 1, 2)]
    texCoord2f[] primvars:st = [(0, 0), (1, 0), (1, 1), (0, 1)] (interpolation = "faceVarying")
    int[] primvars:st:indices = [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3]
    int[] holeIndices = [2]
    rel material:binding = </Card/Paint>
    def GeomSubset "Back"
    {
        uniform token elementType = "face"
        int[] indices = [1]
        rel material:binding = </Card/Plain>
    }
    def Material "Paint"
    {
        token outputs:surface.connect = </Card/Paint/Surface.outputs:surface>
        def Shader "Surface"
        {
            uniform token info:id = "UsdPreviewSurface"
            color3f inputs:diffuseColor.connect = </Card/Paint/Picture.outputs:rgb>
            token outputs:surface
        }
        def Shader "Picture"
        {
            uniform token info:id = "UsdUVTexture"
            asset inputs:file = @checks.png@
            float2 inputs:st.connect = </Card/Paint/Where.outputs:result>
            float3 outputs:rgb
        }
        def Shader "Where"
        {
            uniform token info:id = "UsdPrimvarReader_float2"
            string inputs:varname = "st"
            float2 outputs:result
        }
    }
    def Material "Plain"
    {
        token outputs:surface.connect = </Card/Plain/Surface.outputs:surface>
        def Shader "Surface"
        {
            uniform token info:id = "UsdPreviewSurface"
            color3f inputs:diffuseColor = (0, 1, 0)
            token outputs:surface
        }
    }
}
"#;
    let package = zip(&[("card.usda", text.as_bytes()), ("checks.png", &fixtures::checks())], true);
    let model = alone("card.usdz", package).unwrap();
    check(&model, [1., 1., 1.], 4, 1);
    let [front, back] = &model.meshes[..] else { panic!("a mesh for each material") };
    assert_eq!((front.texture, front.color, back.texture), (Some(0), None, None));
    assert_eq!(back.color.unwrap().bytes(), [0, 255, 0, 255]);
    // The first row of a picture is its top; USD counts from the bottom.
    assert_eq!(front.uvs, [[0., 1.], [1., 1.], [1., 0.], [0., 0.]]);
    assert_eq!((model.textures[0].width, model.textures[0].height), (32, 32));
}

// STEP, IGES, BREP.

#[test]
fn a_steps_solids_are_named_coloured_and_in_their_unit() {
    let model = alone("a.step", fixtures::step()).unwrap();
    check(&model, [80., 50., 40.], 36, 3);
    assert_eq!(names(&model), ["Housing", "Lid", "Post"]);
    assert_eq!((model.unit, model.up), (Some(Unit::Millimeter), Up::Z));
    let edges: Vec<_> = model.meshes.iter().map(|mesh| mesh.edges.len()).collect();
    assert_eq!(edges, [24; 3], "a box's edges, no diagonals");
    let [red, _, blue] = color(&model, 2);
    assert!(red > blue, "orange");

    let inch = alone("a.stp", fixtures::step_in_inches()).unwrap();
    check(&inch, [2., 1., 0.5], 12, 1);
    assert_eq!(inch.unit, Some(Unit::Inch));
}

#[test]
fn an_iges_and_a_brep_are_their_surfaces() {
    let iges = alone("a.igs", fixtures::iges()).unwrap();
    check(&iges, [30., 20., 10.], 12, 1);
    assert_eq!(iges.unit, Some(Unit::Millimeter));
    let brep = alone("a.brep", fixtures::BREP).unwrap();
    check(&brep, [20., 10., 0.], 2, 1);
    assert_eq!(brep.unit, None);
}

/// Each part's surface.
fn areas(model: &Model) -> Vec<f64> {
    let mut areas = vec![0.0; model.parts.len()];
    for instance in &model.instances {
        let mesh = &model.meshes[instance.mesh];
        for corners in mesh.corners() {
            let [a, b, c] = corners.map(|corner| {
                instance.transform.apply(mesh.positions[corner as usize]).map(f64::from)
            });
            let side = |to: [f64; 3]| [0, 1, 2].map(|axis| to[axis] - a[axis]);
            let ([x, y, z], [u, v, w]) = (side(b), side(c));
            let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
            areas[instance.part] += normal.iter().map(|part| part * part).sum::<f64>().sqrt() / 2.0;
        }
    }
    areas
}

/// Triangles lie inside a curve: a little under its surface.
#[track_caller]
fn check_area(found: f64, whole: f64) {
    assert!((0.985..1.002).contains(&(found / whole)), "{found}, not {whole}");
}

/// Whether every triangle faces the way its corners' normals do, and every
/// normal away from the middle of its part.
fn faces_out(model: &Model, part: usize) -> bool {
    let instance = model.instances.iter().find(|instance| instance.part == part).unwrap();
    let mesh = &model.meshes[instance.mesh];
    mesh.corners().iter().all(|corners| {
        let [a, b, c] = corners.map(|corner| mesh.positions[corner as usize]);
        let side = |to: [f32; 3]| [0, 1, 2].map(|axis| to[axis] - a[axis]);
        let ([x, y, z], [u, v, w]) = (side(b), side(c));
        let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
        corners.iter().all(|corner| {
            let own = mesh.normals[*corner as usize];
            normal.iter().zip(own).map(|(a, b)| a * b).sum::<f32>() > 0.0
        })
    })
}

/// Each of `curved_step`'s bodies: its surface.
fn curved_areas() -> [f64; 5] {
    use std::f64::consts::PI;
    let slope = |r: f64| (1.0 + r * r / 100.0).sqrt();
    // The bowl's by adding up; its hole's in closed form.
    let steps = 400;
    let step = 20.0 / f64::from(steps);
    let middle = |at: i32| (f64::from(at) + 0.5) * step - 10.0;
    let square: f64 = (0..steps * steps)
        .map(|at| slope(middle(at % steps).hypot(middle(at / steps))) * step * step)
        .sum();
    let hole = 2.0 * PI * 100.0 / 3.0 * (slope(5.0).powi(3) - 1.0);
    [
        2.0 * PI * 10.0 * 20.0 + 2.0 * PI * 100.0,
        PI * 15.0 * 125f64.sqrt() + PI * 125.0,
        4.0 * PI * 25.0,
        4.0 * PI * PI * 30.0,
        square - hole,
    ]
}

#[test]
fn a_steps_curved_faces_are_whole_and_face_out() {
    let model = alone("a.step", fixtures::curved_step()).unwrap();
    assert_eq!(model.notes, [""; 0]);
    assert_eq!(names(&model), ["Turned", "Turned", "Whole", "Whole", "Bowl"]);
    for (part, (found, whole)) in areas(&model).into_iter().zip(curved_areas()).enumerate() {
        check_area(found, whole);
        assert!(faces_out(&model, part), "part {part}");
    }
    let ball = model.parts[2].bounds.unwrap();
    for axis in 0..3 {
        assert!((ball.max[axis] - ball.min[axis] - 10.0).abs() < 0.1, "{ball:?}");
    }
}

#[test]
fn the_inside_of_a_ring_that_goes_through_itself_is_a_dome() {
    use std::f64::consts::PI;
    let model = alone("a.step", fixtures::domed_step()).unwrap();
    assert_eq!(model.notes, [""; 0]);
    assert!(faces_out(&model, 0));
    let high = |out: f64| (400.0 - (out + 8.0) * (out + 8.0)).sqrt();
    let bounds = model.bounds().unwrap();
    assert!((f64::from(bounds.max[2]) - high(0.0)).abs() < 0.02, "{bounds:?}");
    // Rings of it, added up. The mesh's own volume is less where a face is
    // turned over.
    let whole: f64 = (0..1000)
        .map(|at| (f64::from(at) + 0.5) * 0.005)
        .map(|out| 2.0 * PI * out * (high(out) - high(5.0)) * 0.005)
        .sum();
    let mesh = &model.meshes[0];
    let found: f64 = mesh
        .corners()
        .iter()
        .map(|corners| {
            let [a, b, c] = corners.map(|corner| mesh.positions[corner as usize].map(f64::from));
            let [x, y, z] =
                [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            (a[0] * x + a[1] * y + a[2] * z) / 6.0
        })
        .sum();
    assert!((0.96..1.002).contains(&(found / whole)), "{found}, not {whole}");
    assert!(mesh.triangles() < 1500, "{} triangles", mesh.triangles());
}

#[test]
fn an_igess_curved_surfaces_are_trimmed() {
    let model = alone("a.igs", fixtures::curved_iges()).unwrap();
    assert_eq!(model.notes, [""; 0]);
    let quarter = std::f64::consts::PI / 2.0 * 100.0;
    check_area(areas(&model).iter().sum(), curved_areas()[4] + quarter * 2.0);
}

#[test]
fn a_breps_curved_faces_are_whole_and_moved() {
    let model = alone("a.brep", fixtures::CURVED_BREP).unwrap();
    assert_eq!(model.notes, [""; 0]);
    check_area(areas(&model).iter().sum(), curved_areas()[0]);
    assert!(faces_out(&model, 0));
    let bounds = model.bounds().unwrap();
    assert!((bounds.min[0] + 5.0).abs() < 0.05 && bounds.max[0] == 15.0, "{bounds:?}");
}

#[test]
fn a_larger_stl_is_one_piece() {
    let data = fixtures::large_stl(20_000);
    let count = (data.len() - 84) / 50;
    let model = alone("ring.stl", data).unwrap();
    assert_eq!((model.triangles(), model.shells), (count, Some(1)));
    let mesh = &model.meshes[0];
    assert!(mesh.positions.len() == count / 2, "its corners are shared: {}", mesh.positions.len());
}

// Which format.

#[test]
fn a_format_is_found_by_name_then_by_what_is_in_it() {
    for (name, data) in fixtures::all() {
        let (_, extension) = name.rsplit_once('.').unwrap();
        let known = Format::of(name, &data);
        if matches!(extension, "mtl" | "png" | "bin") {
            assert_eq!(known, None, "{name}");
            continue;
        }
        assert!(known.is_some(), "{name}");
        // What its first bytes tell without a name.
        let tells = !matches!(extension, "igs" | "obj" | "gltf");
        assert_eq!(Format::of("download", &data).is_some(), tells, "{name} without its name");
    }
}

#[test]
fn an_empty_file_is_said_to_be() {
    let empty = read_with("a.stl", b"", &overterm_model3d::NoSiblings, &Limits::default());
    assert_eq!(empty.unwrap_err().sentence, "This file is empty.");
}
