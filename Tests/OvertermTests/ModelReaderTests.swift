import OvertermModelKit
import XCTest

@testable import OvertermE2E

/// The 3D preview's readers (Sources/OvertermModelKit): what each format's
/// file comes to, and what a damaged or a hostile one is told — a sentence,
/// never a crash, never a read outside its folder.
final class ModelReaderTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-models-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDown() { try? FileManager.default.removeItem(at: folder) }

    private func sentence(_ data: Data, _ format: ModelFormat, limits: ModelLimits = .standard, file: StaticString = #filePath, line: UInt = #line) -> String {
        do {
            let model = try ModelReader.read(data, format: format, siblings: SiblingFiles(of: folder.appendingPathComponent("model")), limits: limits)
            XCTFail("read as \(model.triangleCount) triangles", file: file, line: line)
            return ""
        } catch let error as ModelError {
            XCTAssertTrue(error.sentence.hasSuffix("."), error.sentence, file: file, line: line)
            return error.sentence
        } catch {
            XCTFail("\(error)", file: file, line: line)
            return ""
        }
    }

    private func check(_ model: Model3D, size: SIMD3<Float>, triangles: Int, parts: Int, file: StaticString = #filePath, line: UInt = #line) {
        let found = model.bounds?.size ?? .zero
        for axis in 0..<3 { XCTAssertEqual(found[axis], size[axis], accuracy: max(size[axis], 1) * 1e-4, "axis \(axis)", file: file, line: line) }
        XCTAssertEqual(model.triangleCount, triangles, file: file, line: line)
        XCTAssertEqual(model.parts.count, parts, file: file, line: line)
    }

    // MARK: STL

    func testABinarySTLIsItsTrianglesAndItsSeparateBodies() throws {
        let model = try ModelReader.read(ModelFixtures.binarySTL, format: .stl)
        check(model, size: [60, 20, 30], triangles: 24, parts: 1)
        XCTAssertEqual(model.shells, 2)
        XCTAssertNil(model.unit, "an STL says no unit")
        XCTAssertEqual(model.up, .z)
        XCTAssertEqual(model.meshes[0].vertexCount, 16, "corners shared again")
        XCTAssertEqual(model.meshes[0].edges.count, 24 * 2, "each box's twelve edges, none of its diagonals")
    }

    func testAnASCIISTLReadsHoweverItsLinesRun() throws {
        let plain = try ModelReader.read(ModelFixtures.asciiSTL(), format: .stl)
        check(plain, size: [40, 25, 10], triangles: 12, parts: 1)
        let oneLine = Data(String(decoding: ModelFixtures.asciiSTL(), as: UTF8.self).replacingOccurrences(of: "\n", with: " ").utf8)
        check(try ModelReader.read(oneLine, format: .stl), size: [40, 25, 10], triangles: 12, parts: 1)
        let windows = Data(String(decoding: ModelFixtures.asciiSTL(), as: UTF8.self).replacingOccurrences(of: "\n", with: "\r\n").uppercased().utf8)
        check(try ModelReader.read(windows, format: .stl), size: [40, 25, 10], triangles: 12, parts: 1)
    }

    func testABinarySTLThatStartsWithSolidIsBinary() throws {
        var data = ModelFixtures.binarySTL
        data.replaceSubrange(0..<5, with: Data("solid".utf8))
        check(try ModelReader.read(data, format: .stl), size: [60, 20, 30], triangles: 24, parts: 1)
    }

    func testADamagedSTLSaysSo() throws {
        let cut = try ModelReader.read(ModelFixtures.binarySTL.prefix(84 + 50 * 10 + 7), format: .stl)
        XCTAssertEqual(cut.triangleCount, 10)
        XCTAssertTrue(cut.notes.contains { $0.contains("cut short") }, "\(cut.notes)")
        _ = sentence(Data(), .stl)
        _ = sentence(Data("solid nothing\nendsolid nothing\n".utf8), .stl)
        _ = sentence(Data("solid x facet normal 0 0 0 outer loop vertex a b c".utf8), .stl)
        _ = sentence(Data([UInt8](repeating: 0xFF, count: 300)), .stl)
        var claims = ModelFixtures.binarySTL
        claims.replaceSubrange(80..<84, with: [0xFF, 0xFF, 0xFF, 0xFF])
        XCTAssertEqual(try ModelReader.read(claims, format: .stl).triangleCount, 24, "what is there, not what it says")
        // NaN and infinity in a corner.
        var broken = ModelFixtures.binarySTL
        broken.replaceSubrange(96..<100, with: [0, 0, 0xC0, 0x7F])
        if let model = try? ModelReader.read(broken, format: .stl) {
            XCTAssertTrue(model.meshes.allSatisfy { $0.positions.allSatisfy(\.isFinite) })
        }
    }

    func testMoreTrianglesThanTheCapAreRefusedPlainly() {
        var limits = ModelLimits.standard
        limits.triangles = 20
        XCTAssertTrue(sentence(ModelFixtures.binarySTL, .stl, limits: limits).contains("20"))
        XCTAssertTrue(sentence(ModelFixtures.threeMF, .threeMF, limits: limits).contains("20"))
        XCTAssertTrue(sentence(ModelFixtures.glb(), .glb, limits: limits).contains("20"))
        XCTAssertTrue(
            sentence(
                ModelFixtures.ply(binary: false), .ply,
                limits: {
                    var few = limits; few.triangles = 5; return few
                }()
            ).contains("5"))
    }

    // MARK: OBJ

    private func writeOBJ() throws -> URL {
        let file = folder.appendingPathComponent("tower.obj")
        try Data(ModelFixtures.obj.utf8).write(to: file)
        try Data(ModelFixtures.mtl.utf8).write(to: folder.appendingPathComponent("paint.mtl"))
        try ModelFixtures.checks.write(to: folder.appendingPathComponent("checks.png"))
        return file
    }

    private let picture: ModelPictureDecoder = { _, _ in Model3D.Texture(width: 1, height: 1, rgba: Data([255, 255, 255, 255])) }

    func testAnOBJHasItsGroupsMaterialsAndPicture() throws {
        let file = try writeOBJ()
        let model = try ModelReader.read(Data(contentsOf: file), format: .obj, siblings: SiblingFiles(of: file), picture: picture)
        check(model, size: [25, 20, 10], triangles: 24, parts: 2)
        XCTAssertEqual(model.parts.map(\.name), ["Base", "Tower"])
        XCTAssertEqual(model.up, .y)
        let red = try XCTUnwrap(model.meshes[model.instances[0].mesh].color)
        XCTAssertGreaterThan(red & 0xFF, red >> 8 & 0xFF, "red")
        XCTAssertEqual(model.meshes[model.instances[1].mesh].texture, 0)
        XCTAssertEqual(model.textures.count, 1)
        XCTAssertEqual(model.notes, [])
    }

    func testAnOBJReadsNothingOutsideItsFolder() throws {
        // A secret beside the folder, and a link to it inside.
        let inside = folder.appendingPathComponent("in", isDirectory: true)
        try FileManager.default.createDirectory(at: inside, withIntermediateDirectories: true)
        let secret = folder.appendingPathComponent("secret.mtl")
        try Data(ModelFixtures.mtl.utf8).write(to: secret)
        try FileManager.default.createSymbolicLink(at: inside.appendingPathComponent("link.mtl"), withDestinationURL: secret)
        let file = inside.appendingPathComponent("a.obj")
        for name in ["../secret.mtl", secret.path, "link.mtl", "x/../../secret.mtl", "~/secret.mtl", "file://\(secret.path)", "..\\secret.mtl"] {
            let data = Data(ModelFixtures.obj.replacingOccurrences(of: "paint.mtl", with: name).utf8)
            try data.write(to: file)
            XCTAssertThrowsError(try SiblingFiles(of: file).read(name, atMost: 1 << 20), name)
            let model = try ModelReader.read(data, format: .obj, siblings: SiblingFiles(of: file), picture: picture)
            XCTAssertEqual(model.triangleCount, 24)
            XCTAssertTrue(model.meshes.allSatisfy { $0.color == nil && $0.texture == nil }, name)
            XCTAssertFalse(model.notes.isEmpty, "said that \(name) wasn't read")
        }
        // A folder and a pipe are no file.
        XCTAssertThrowsError(try SiblingFiles(of: file).read(".", atMost: 1 << 20))
        mkfifo(inside.appendingPathComponent("pipe").path, 0o600)
        XCTAssertThrowsError(try SiblingFiles(of: file).read("pipe", atMost: 1 << 20))
    }

    func testAnOBJsPolygonsNegativeNumbersAndDamage() throws {
        let pentagon = Data("v 0 0 0\nv 2 0 0\nv 3 2 0\nv 1 1 0\nv 0 2 0\nf -5 -4 -3 -2 -1\n".utf8)
        XCTAssertEqual(try ModelReader.read(pentagon, format: .obj).triangleCount, 3, "a face of five, one corner inwards")
        XCTAssertTrue(sentence(Data("v 0 0 0\nv 1 0 0\nf 1 2 9\n".utf8), .obj).contains("damaged"))
        _ = sentence(Data("v 0 0 0\nf 1 1 0\n".utf8), .obj)
        _ = sentence(Data("v x y z\nf 1 2 3\n".utf8), .obj)
        _ = sentence(Data("hello\n".utf8), .obj)
        _ = sentence(Data("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 99999999999999999999 1 2\n".utf8), .obj)
    }

    // MARK: PLY

    func testAPLYIsReadAsTextAndAsBinaryWithItsColours() throws {
        for binary in [false, true] {
            let model = try ModelReader.read(ModelFixtures.ply(binary: binary), format: .ply)
            check(model, size: [30, 30, 30], triangles: 12, parts: 1)
            XCTAssertEqual(model.meshes[0].vertexColors.count, 8)
            XCTAssertEqual(model.meshes[0].vertexColors[7] & 0xFF_FFFF, 0xF0_F0F0)
        }
    }

    func testADamagedPLYSaysSo() {
        _ = sentence(ModelFixtures.ply(binary: true).dropLast(20), .ply)
        _ = sentence(ModelFixtures.ply(binary: false).dropLast(20), .ply)
        _ = sentence(Data("ply\nformat ascii 1.0\nelement vertex 99999999999\nproperty float x\nproperty float y\nproperty float z\nend_header\n".utf8), .ply)
        _ = sentence(Data("ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nend_header\n1\n".utf8), .ply)
        _ = sentence(Data("ply\n".utf8), .ply)
        _ = sentence(Data("not one".utf8), .ply)
        let index = String(decoding: ModelFixtures.ply(binary: false), as: UTF8.self).replacingOccurrences(of: "3 0 2 3\n", with: "3 0 2 300\n")
        XCTAssertTrue(sentence(Data(index.utf8), .ply).contains("damaged"))
    }

    // MARK: 3MF

    func testA3MFsUnitsPlacesPartsAndColours() throws {
        let model = try ModelReader.read(ModelFixtures.threeMF, format: .threeMF)
        check(model, size: [60, 40, 28], triangles: 36, parts: 3)
        XCTAssertEqual(model.unit, .millimeter)
        XCTAssertEqual(model.parts[0].name, "Base")
        XCTAssertEqual(model.parts[1].bounds, Model3D.Bounds(min: [10, 16, 8], max: [18, 24, 28]))
        XCTAssertEqual(model.parts[2].bounds, Model3D.Bounds(min: [42, 16, 8], max: [50, 24, 28]))
        let base = model.meshes[model.instances[0].mesh]
        XCTAssertEqual(base.triangleColors.filter { $0 & 0xFF_FFFF == 0x40_A020 }.count, 2, "its top, green")
        XCTAssertEqual(model.instances[0].color.map { $0 & 0xFF_FFFF }, 0xD0_5020, "blue")
        XCTAssertEqual(model.instances[1].color.map { $0 & 0xFF_FFFF }, 0x20_20D0, "red")
    }

    func testABambuProjectHasItsPartsNamedColouredAndNoModifier() throws {
        let model = try ModelReader.read(ModelFixtures.bambu3MF, format: .threeMF)
        check(model, size: [30, 30, 15], triangles: 24, parts: 2)
        XCTAssertEqual(model.parts.map(\.name), ["Lamp — Foot", "Lamp — Shade"])
        XCTAssertEqual(model.bounds?.min, [100, 100, 0], "where the plate has it")
        XCTAssertEqual(model.instances.map { ($0.color ?? 0) & 0xFF_FFFF }, [0x20_80F0, 0xE0_C040])
        XCTAssertEqual(model.notes, ["1 modifier, which isn't part of the model, isn't shown."])
    }

    func testAPrusaProjectsVolumesAreParts() throws {
        let model = try ModelReader.read(ModelFixtures.prusa3MF, format: .threeMF)
        check(model, size: [20, 20, 15], triangles: 24, parts: 2)
        XCTAssertEqual(model.parts.map(\.name), ["Plate", "Letters"])
        XCTAssertEqual(model.instances.map { ($0.color ?? 0) & 0xFF_FFFF }, [0x00_00FF, 0x00_FF00], "an extruder's own colour before its filament's")
    }

    private func threeMF(_ body: String, head: String = ModelFixtures.modelOpen) -> Data { ModelFixtures.threeMF(model: head + body) }

    func testAHostile3MFIsASentence() {
        // A bomb: a megabyte of nothing in a kilobyte, over a small cap.
        var limits = ModelLimits.standard
        limits.unzippedBytes = 1 << 20
        let bomb = ModelFixtures.threeMF(model: ModelFixtures.modelOpen + String(repeating: " ", count: 4 << 20) + "</model>")
        XCTAssertLessThan(bomb.count, 20_000)
        XCTAssertTrue(sentence(bomb, .threeMF, limits: limits).contains("unpacks to more than"))
        // A document type: entities, inside or out, are never read.
        let entity = "<?xml version=\"1.0\"?><!DOCTYPE model [<!ENTITY a \"aaaa\"><!ENTITY x SYSTEM \"file:///etc/passwd\">]><model>&x;</model>"
        XCTAssertFalse(sentence(ModelFixtures.threeMF(model: entity), .threeMF).isEmpty)
        // Nested without end.
        let deep = threeMF(String(repeating: "<a>", count: 100_000))
        XCTAssertTrue(sentence(deep, .threeMF).contains("deep"))
        // Made of itself; made of one that isn't there.
        let circle = "<resources><object id=\"1\"><components><component objectid=\"1\"/></components></object></resources><build><item objectid=\"1\"/></build></model>"
        XCTAssertTrue(sentence(threeMF(circle), .threeMF).contains("circle"))
        _ = sentence(threeMF(circle.replacingOccurrences(of: "component objectid=\"1\"", with: "component objectid=\"7\"")), .threeMF)
        _ = sentence(threeMF("<resources/><build><item objectid=\"7\"/></build></model>"), .threeMF)
        // Two of two of two…: 2³⁰ of a box.
        var doubling = "<resources><object id=\"1\">\(ModelFixtures.meshXML([1, 1, 1]))</object>"
        for id in 2...31 { doubling += "<object id=\"\(id)\"><components><component objectid=\"\(id - 1)\"/><component objectid=\"\(id - 1)\"/></components></object>" }
        let started = Date()
        XCTAssertTrue(sentence(threeMF(doubling + "</resources><build><item objectid=\"31\"/></build></model>"), .threeMF).contains("Too many"))
        XCTAssertLessThan(Date().timeIntervalSince(started), 5)
        // A point and a place that aren't.
        let mesh =
            "<resources><object id=\"1\"><mesh><vertices><vertex x=\"0\" y=\"0\" z=\"0\"/></vertices><triangles><triangle v1=\"0\" v2=\"1\" v3=\"2\"/></triangles></mesh></object></resources><build><item objectid=\"1\"/></build></model>"
        XCTAssertTrue(sentence(threeMF(mesh), .threeMF).contains("damaged"))
        _ = sentence(threeMF(mesh.replacingOccurrences(of: "x=\"0\"", with: "x=\"nan\"")), .threeMF)
        _ = sentence(threeMF(mesh.replacingOccurrences(of: "<item objectid=\"1\"", with: "<item objectid=\"1\" transform=\"1 2 3\"")), .threeMF)
    }

    func testABrokenZipIsASentence() {
        let whole = ModelFixtures.threeMF
        for length in [0, 3, 22, whole.count / 2, whole.count - 1] { _ = sentence(whole.prefix(length), .threeMF) }
        _ = sentence(ModelFixtures.zip([("readme.txt", Data("hi".utf8))]), .threeMF)
        // Every byte of it turned over, one at a time: a model or a sentence.
        for index in stride(from: 0, to: whole.count, by: 3) {
            var bent = whole
            bent[index] ^= 0xFF
            _ = try? ModelReader.read(bent, format: .threeMF)
        }
    }

    // MARK: glTF

    func testAGLTFIsItsScenePlacedAndColoured() throws {
        let file = folder.appendingPathComponent("table.gltf")
        try Data(ModelFixtures.gltf().utf8).write(to: file)
        try ModelFixtures.gltfBuffer.write(to: folder.appendingPathComponent("table.bin"))
        let beside = try ModelReader.read(Data(contentsOf: file), format: .gltf, siblings: SiblingFiles(of: file))
        let binary = try ModelReader.read(ModelFixtures.glb(), format: .glb)
        let inline = ModelFixtures.gltf(buffer: "data:application/octet-stream;base64,\(ModelFixtures.gltfBuffer.base64EncodedString())")
        for model in [beside, binary, try ModelReader.read(Data(inline.utf8), format: .gltf)] {
            check(model, size: [1.2, 0.76, 0.8], triangles: 60, parts: 5)
            XCTAssertEqual(model.unit, .meter)
            XCTAssertEqual(model.up, .y)
            XCTAssertEqual(Set(model.parts.map(\.name)), ["Top", "Leg"])
        }
    }

    func testAGLTFReadsNothingOutsideItsFolderAndNoNetwork() throws {
        let inside = folder.appendingPathComponent("in", isDirectory: true)
        try FileManager.default.createDirectory(at: inside, withIntermediateDirectories: true)
        try ModelFixtures.gltfBuffer.write(to: folder.appendingPathComponent("table.bin"))
        let file = inside.appendingPathComponent("a.gltf")
        for name in ["../table.bin", "%2e%2e/table.bin", folder.path + "/table.bin", "https://example.com/table.bin", "missing.bin"] {
            XCTAssertThrowsError(try ModelReader.read(Data(ModelFixtures.gltf(buffer: name).utf8), format: .gltf, siblings: SiblingFiles(of: file)), name) {
                XCTAssertTrue($0 is ModelError)
            }
        }
    }

    func testADamagedGLTFIsASentence() {
        let json = ModelFixtures.gltf(buffer: nil)
        _ = sentence(Data("{}".utf8), .gltf)
        _ = sentence(Data("[1".utf8), .gltf)
        _ = sentence(ModelFixtures.glb().prefix(40), .glb)
        for (from, to) in [
            ("\"count\":36", "\"count\":3600000000"), ("\"count\":36", "\"count\":-3"), ("\"byteOffset\":96", "\"byteOffset\":-96"), ("\"byteOffset\":96", "\"byteOffset\":160"),
            ("\"bufferView\":1", "\"bufferView\":9"), ("\"POSITION\":0", "\"POSITION\":44"), ("[1,2,3,4,5]", "[0]"), ("\"byteLength\":168", "\"byteLength\":9223372036854775807"),
            ("\"componentType\":5123", "\"componentType\":77"), ("\"mesh\":0", "\"mesh\":12"),
        ] {
            XCTAssertTrue(json.contains(from), from)
            // A model without what was wrong, or a sentence; never a crash.
            _ = try? ModelReader.read(ModelFixtures.glb(json: json.replacingOccurrences(of: from, with: to)), format: .glb)
        }
    }

    /// Each format's own file, cut anywhere and with any byte turned over: a
    /// model or a sentence. A crash here fails the run.
    func testNothingCutOrBentCrashesAReader() {
        let files: [(Data, ModelFormat)] = [
            (ModelFixtures.binarySTL, .stl), (ModelFixtures.asciiSTL(), .stl), (Data(ModelFixtures.obj.utf8), .obj), (ModelFixtures.ply(binary: true), .ply),
            (ModelFixtures.ply(binary: false), .ply), (ModelFixtures.glb(), .glb), (ModelFixtures.bambu3MF, .threeMF),
        ]
        var generator = SplitMix(state: 7)
        for (data, format) in files {
            for _ in 0..<400 {
                var bent = data
                for _ in 0..<Int.random(in: 1...4, using: &generator) { bent[Int.random(in: 0..<bent.count, using: &generator)] = UInt8.random(in: 0...255, using: &generator) }
                if Bool.random(using: &generator) { bent = bent.prefix(Int.random(in: 0..<bent.count, using: &generator)) }
                guard let model = try? ModelReader.read(Data(bent), format: format), let wire = try? ModelWire.encode(model) else { continue }
                _ = try? ModelWire.decode(wire)
            }
        }
    }

    private struct SplitMix: RandomNumberGenerator {
        var state: UInt64
        mutating func next() -> UInt64 {
            state &+= 0x9E37_79B9_7F4A_7C15
            var z = state
            z = (z ^ z >> 30) &* 0xBF58_476D_1CE4_E5B9
            z = (z ^ z >> 27) &* 0x94D0_49BB_1331_11EB
            return z ^ z >> 31
        }
    }

    // MARK: From the helper to the app

    func testAModelCrossesWholeAndABentOneIsRefused() throws {
        let file = try writeOBJ()
        for model in [
            try ModelReader.read(ModelFixtures.threeMF, format: .threeMF), try ModelReader.read(ModelFixtures.ply(binary: true), format: .ply),
            try ModelReader.read(Data(contentsOf: file), format: .obj, siblings: SiblingFiles(of: file), picture: picture),
        ] {
            let wire = try ModelWire.encode(model)
            XCTAssertEqual(try ModelWire.decode(wire), model)
            for length in stride(from: 0, to: wire.count, by: max(wire.count / 60, 1)) { XCTAssertThrowsError(try ModelWire.decode(wire.prefix(length))) }
            var generator = SplitMix(state: 11)
            for _ in 0..<500 {
                var bent = wire
                bent[Int.random(in: 0..<bent.count, using: &generator)] = UInt8.random(in: 0...255, using: &generator)
                guard let read = try? ModelWire.decode(bent) else { continue }
                for mesh in read.meshes {
                    XCTAssertTrue(mesh.indices.allSatisfy { Int($0) < mesh.vertexCount })
                    XCTAssertTrue(mesh.edges.allSatisfy { Int($0) < mesh.vertexCount })
                    XCTAssertTrue(mesh.texture.map(read.textures.indices.contains) ?? true)
                }
                XCTAssertTrue(read.instances.allSatisfy { read.meshes.indices.contains($0.mesh) && read.parts.indices.contains($0.part) })
            }
        }
    }
}
