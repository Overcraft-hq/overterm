import AppKit
import OvertermModelKit
import XCTest
import simd

@testable import Overterm
@testable import OvertermE2E

/// The 3D preview over its readers: the helper as the app runs it, the
/// camera, what is said of a model, and its picture.
@MainActor
final class ModelPreviewTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-preview-\(UUID().uuidString)", isDirectory: true)
        try ModelFixtures.write(to: folder)
    }

    override func tearDown() { try? FileManager.default.removeItem(at: folder) }

    /// The helper this build made, beside the tests, over the checkout's files.
    private nonisolated static func tool() throws -> ModelFileReader.Tool {
        let built = Bundle(for: ModelPreviewTests.self).bundleURL.deletingLastPathComponent().appendingPathComponent("OvertermModelReader")
        try XCTSkipUnless(FileManager.default.isExecutableFile(atPath: built.path), "the 3D reader isn't built")
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        return .init(executable: built, resources: root.appendingPathComponent("Resources/cad", isDirectory: true))
    }

    private func read(_ name: String) async throws -> Model3D {
        let format = try XCTUnwrap(ModelFormat.of(extension: (name as NSString).pathExtension))
        return try await ModelFileReader.read(folder.appendingPathComponent(name), format: format, tool: Self.tool())
    }

    private func refusal(_ name: String, seconds: Double = 60) async throws -> String {
        let format = try XCTUnwrap(ModelFormat.of(extension: (name as NSString).pathExtension))
        do {
            _ = try await ModelFileReader.read(folder.appendingPathComponent(name), format: format, tool: Self.tool(), seconds: seconds)
            XCTFail("read")
            return ""
        } catch let error as ModelError { return error.sentence }
    }

    private func check(_ model: Model3D, _ size: SIMD3<Float>, triangles: Int, parts: Int, line: UInt = #line) {
        let found = model.bounds?.size ?? .zero
        for axis in 0..<3 { XCTAssertEqual(found[axis], size[axis], accuracy: 0.01, "axis \(axis)", line: line) }
        XCTAssertEqual(model.triangleCount, triangles, line: line)
        XCTAssertEqual(model.parts.count, parts, line: line)
    }

    // MARK: The helper

    func testTheHelperReadsEveryFormat() async throws {
        check(try await read("two-blocks.stl"), [60, 20, 30], triangles: 24, parts: 1)
        check(try await read("pegs.3mf"), [60, 40, 28], triangles: 36, parts: 3)
        check(try await read("colours.ply"), [30, 30, 30], triangles: 12, parts: 1)
        check(try await read("table.gltf"), [1.2, 0.76, 0.8], triangles: 60, parts: 5)
        check(try await read("table.glb"), [1.2, 0.76, 0.8], triangles: 60, parts: 5)
        let obj = try await read("tower.obj")
        check(obj, [25, 20, 10], triangles: 24, parts: 2)
        XCTAssertEqual(obj.textures.first?.width, 32, "its picture, read inside the sandbox")
        for name in ["stand.usda", "stand.usdz"] {
            let stand = try await read(name)
            check(stand, [40, 30, 20], triangles: 24, parts: 2)
            XCTAssertEqual(stand.unit, .centimeter)
            XCTAssertEqual(stand.up, .z)
        }
    }

    func testTheHelperReadsCADAsSolidsNamedColouredInTheirUnit() async throws {
        let step = try await read("housing.step")
        check(step, [80, 50, 40], triangles: 36, parts: 3)
        XCTAssertEqual(step.parts.map(\.name), ["Housing", "Lid", "Post"])
        XCTAssertEqual(step.unit, .millimeter)
        XCTAssertEqual(step.meshes.map(\.edges.count), [24, 24, 24], "a box's edges, no diagonals")
        let orange = try XCTUnwrap(step.meshes[2].color ?? step.instances[2].color ?? step.meshes[2].triangleColors.first)
        XCTAssertGreaterThan(orange & 0xFF, orange >> 16 & 0xFF)

        try Data(ModelFixtures.step([.init(name: "Inch", size: [2, 1, 0.5], color: [1, 0, 0])], inches: true).utf8).write(to: folder.appendingPathComponent("inch.stp"))
        let inches = try await read("inch.stp")
        check(inches, [2, 1, 0.5], triangles: 12, parts: 1)
        XCTAssertEqual(inches.unit, .inch)

        let iges = try await read("surfaces.igs")
        XCTAssertEqual(iges.triangleCount, 12)
        XCTAssertEqual(iges.bounds.map { length($0.size - [30, 20, 10]) < 0.01 }, true)
        let brep = try await read("square.brep")
        XCTAssertEqual(brep.triangleCount, 2)
        XCTAssertEqual(brep.bounds.map { length($0.size - [20, 10, 0]) < 0.01 }, true)
    }

    func testADamagedFileIsASentenceFromTheHelperToo() async throws {
        for name in ["bad.step", "bad.igs", "bad.brep", "bad.usda", "bad.usdc", "bad.usdz", "bad.stl", "bad.3mf", "bad.glb"] {
            try Data("nothing of the kind".utf8).write(to: folder.appendingPathComponent(name))
            let said = try await refusal(name)
            XCTAssertTrue(said.hasSuffix("."), "\(name): \(said)")
        }
        // Whole at the start, then cut or bent: CAD's readers are C++.
        let step = ModelFixtures.step()
        for (index, text) in [String(step.prefix(step.count / 2)), step.replacingOccurrences(of: "#20", with: "#99999"), step.replacingOccurrences(of: "80.", with: "1.E400")].enumerated() {
            let name = "bent\(index).step"
            try Data(text.utf8).write(to: folder.appendingPathComponent(name))
            do { _ = try await read(name) } catch let error as ModelError { XCTAssertTrue(error.sentence.hasSuffix("."), error.sentence) }
        }
        let missing = try await refusal("missing.stl")
        XCTAssertTrue(missing.hasSuffix("."), missing)
    }

    func testTheHelperReadsNoLinkOutOfItsFolder() async throws {
        let inside = folder.appendingPathComponent("in", isDirectory: true)
        try FileManager.default.createDirectory(at: inside, withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: inside.appendingPathComponent("paint.mtl"), withDestinationURL: folder.appendingPathComponent("paint.mtl"))
        try Data(ModelFixtures.obj.utf8).write(to: inside.appendingPathComponent("tower.obj"))
        let obj = try await read("in/tower.obj")
        XCTAssertTrue(obj.meshes.allSatisfy { $0.color == nil })
        XCTAssertFalse(obj.notes.isEmpty)
        // USD's own sublayers go through Apple's reader: the sandbox holds it.
        try Data("#usda 1.0\n(\n    subLayers = [@../stand.usda@]\n)\n".utf8).write(to: inside.appendingPathComponent("over.usda"))
        let outside = try await refusal("in/over.usda")
        XCTAssertTrue(outside.hasSuffix("."), outside)
    }

    func testAReadingIsStoppedWhenNobodyWaitsAndWhenItTakesTooLong() async throws {
        // A helper that never answers.
        let slow = folder.appendingPathComponent("slow")
        try Data("#!/bin/sh\nexec /bin/sleep 60\n".utf8).write(to: slow)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: slow.path)
        let tool = ModelFileReader.Tool(executable: slow, resources: nil)
        let file = folder.appendingPathComponent("two-blocks.stl")
        let started = Date()
        do {
            _ = try await ModelFileReader.read(file, format: .stl, tool: tool, seconds: 0.5)
            XCTFail("read")
        } catch let error as ModelError { XCTAssertTrue(error.sentence.contains("stopped"), error.sentence) }
        let reading = Task { try await ModelFileReader.read(file, format: .stl, tool: tool) }
        try await Task.sleep(for: .milliseconds(200))
        reading.cancel()
        let answer = await reading.result
        XCTAssertThrowsError(try answer.get()) { XCTAssertTrue($0 is CancellationError, "\($0)") }
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
        // One that dies, and one that isn't there.
        try Data("#!/bin/sh\nkill -SEGV $$\n".utf8).write(to: slow)
        do {
            _ = try await ModelFileReader.read(file, format: .stl, tool: tool)
            XCTFail("read")
        } catch let error as ModelError { XCTAssertTrue(error.sentence.contains("gave up"), error.sentence) }
        do {
            _ = try await ModelFileReader.read(file, format: .stl, tool: nil)
            XCTFail("read")
        } catch let error as ModelError { XCTAssertTrue(error.sentence.contains("no 3D reader"), error.sentence) }
    }

    // MARK: What the editor takes for one

    func testA3DFileIsKnownByItsNameThenItsBytes() throws {
        XCTAssertEqual(FileViewKind.of("part.STL"), .model(.stl, isText: true))
        XCTAssertEqual(FileViewKind.of("part.3mf"), .model(.threeMF, isText: false))
        XCTAssertEqual(FileViewKind.of("a.stp"), .model(.step, isText: true))
        XCTAssertEqual(FileViewKind.of("a.stp")?.previewKind, .model)
        XCTAssertNil(FileViewKind.of("a.mtl"))
        func document(_ name: String) -> EditorDocument {
            let document = EditorDocument()
            document.load(folder.appendingPathComponent(name))
            return document
        }
        XCTAssertTrue(document("two-blocks.stl").isPreviewOnly, "binary: only ever a preview")
        let ascii = document("bracket.stl")
        XCTAssertEqual(ascii.viewKind, .model(.stl, isText: true))
        XCTAssertNil(ascii.unavailable)
        XCTAssertTrue(ascii.text.hasPrefix("solid bracket"))
        XCTAssertTrue(document("pegs.3mf").isPreviewOnly)
        XCTAssertTrue(document("colours.ply").isPreviewOnly)
        XCTAssertNil(document("housing.step").unavailable)
        XCTAssertTrue(FileViewKind.of("a.stl")!.isSameKind(as: .model(.stl, isText: false)))
        XCTAssertFalse(FileViewKind.of("a.stl")!.isSameKind(as: .model(.obj, isText: true)))
    }

    // MARK: The camera

    private let bounds = Model3D.Bounds(min: [10, 0, 0], max: [110, 40, 30])

    private func seen(_ camera: ModelCamera, _ point: SIMD3<Float>, aspect: Float) -> SIMD3<Float> {
        let clip = camera.matrix(aspect: aspect, center: bounds.center, radius: length(bounds.size) / 2) * SIMD4(point, 1)
        return SIMD3(clip.x, clip.y, clip.z) / clip.w
    }

    func testFitShowsAllOfItFromAnywhereAndNoMoreThanItNeeds() {
        for view in ModelCamera.View.allCases {
            for flat in [false, true] {
                for aspect: Float in [0.5, 1, 2.2] {
                    var camera = ModelCamera()
                    camera.isOrthographic = flat
                    camera.look(from: view)
                    camera.fit(bounds, aspect: aspect)
                    XCTAssertEqual(camera.standardView, view)
                    var widest: Float = 0
                    for corner in 0..<8 {
                        let point = SIMD3(corner & 1 == 0 ? bounds.min.x : bounds.max.x, corner & 2 == 0 ? bounds.min.y : bounds.max.y, corner & 4 == 0 ? bounds.min.z : bounds.max.z)
                        let at = seen(camera, point, aspect: aspect)
                        widest = max(widest, abs(at.x), abs(at.y))
                        XCTAssertTrue((-0.001...1.001).contains(at.z), "\(view) \(flat) \(at)")
                    }
                    XCTAssertLessThanOrEqual(widest, 1, "\(view) \(flat) \(aspect)")
                    XCTAssertGreaterThan(widest, 0.6, "\(view) \(flat) \(aspect)")
                }
            }
        }
    }

    func testTheStandardViewsLookWhereTheySay() {
        var camera = ModelCamera()
        camera.look(from: .front)
        XCTAssertEqual(length(camera.axes.right - [1, 0, 0]), 0, accuracy: 1e-5)
        XCTAssertEqual(length(camera.axes.up - [0, 0, 1]), 0, accuracy: 1e-5)
        camera.look(from: .top)
        XCTAssertEqual(length(camera.axes.up - [0, 1, 0]), 0, accuracy: 1e-5)
        camera.look(from: .right)
        XCTAssertEqual(length(camera.axes.right - [0, 1, 0]), 0, accuracy: 1e-5)
    }

    func testTheCameraTurnsPansAndZoomsWithinReason() {
        var camera = ModelCamera()
        camera.fit(bounds, aspect: 1)
        for _ in 0..<50 { camera.orbit(13, 40, height: 300) }
        XCTAssertEqual(camera.rise, .pi / 2, accuracy: 1e-5, "never over the top")
        camera.look(from: .front)
        // What is under the pointer stays under it.
        let before = seen(camera, camera.target, aspect: 1)
        camera.pan(30, 0, height: 300)
        camera.zoom(3, at: [0.4, -0.2], within: 50)
        XCTAssertEqual(before.x, 0, accuracy: 1e-4)
        let held = camera
        camera.zoom(2, at: [0.5, 0.5], within: 50)
        camera.zoom(0.5, at: [0.5, 0.5], within: 50)
        XCTAssertEqual(length(camera.target - held.target), 0, accuracy: 1e-3)
        for _ in 0..<200 { camera.zoom(2, within: 50) }
        XCTAssertGreaterThan(camera.half, 0)
        for _ in 0..<200 { camera.zoom(0.5, within: 50) }
        XCTAssertLessThanOrEqual(camera.half, 1000.1)
        camera.zoom(.nan, within: 50)
        camera.fit(.init(min: [1, 1, 1], max: [1, 1, 1]), aspect: 1)
        XCTAssertTrue(camera.half.isFinite && camera.half > 0)
        XCTAssertEqual(ModelGrid.step(for: 100), 10)
        XCTAssertEqual(ModelGrid.step(for: 0.23), 0.02, accuracy: 1e-6)
        XCTAssertEqual(ModelGrid.step(for: .nan), 1)
    }

    // MARK: What is said, and drawn

    private func preview(_ model: Model3D) throws -> ModelPreview {
        guard let gpu = try? ModelGPU.shared() else { throw XCTSkip("no Metal device here") }
        return ModelPreview(scene: try ModelScene(model, gpu: gpu), bytes: 2048)
    }

    func testItsLineSaysSizeTrianglesBodiesAndAMissingUnit() throws {
        let stl = try preview(ModelReader.read(ModelFixtures.binarySTL, format: .stl))
        XCTAssertTrue(stl.status.hasPrefix("60 × 20 × 30 mm (STL says no unit: taken as mm) — 24 triangles — 2 separate bodies"), stl.status)
        XCTAssertTrue(stl.spoken("a.stl").contains("60 by 20 by 30 millimeters"), stl.spoken("a.stl"))
        let pegs = try preview(ModelReader.read(ModelFixtures.threeMF, format: .threeMF))
        XCTAssertTrue(pegs.status.hasPrefix("60 × 40 × 28 mm — 36 triangles — 3 bodies"), pegs.status)
        XCTAssertTrue(pegs.showsParts)
        pegs.setPart(0, shown: false)
        XCTAssertTrue(pegs.status.hasPrefix("40 × 8 × 20 mm — 24 triangles — 2 of 3 bodies shown"), pegs.status)
        pegs.showOnly(1)
        XCTAssertEqual(pegs.hidden, [0, 2])
        pegs.showOnly(1)
        XCTAssertEqual(pegs.hidden, [])
        XCTAssertEqual(ModelPreview.names([.init(name: "Leg"), .init(name: ""), .init(name: "Leg")]), ["Leg (1)", "Part 2", "Leg (2)"])
        XCTAssertEqual([12345.6, 1234.5, 12.5, 0.0125, 40, 0].map { ModelPreview.measure($0) }, ["12,346", "1234", "12.5", "0.0125", "40", "0"])
    }

    func testAFileWrittenAgainKeepsTheCameraAndWhatWasHidden() throws {
        let preview = try preview(ModelReader.read(ModelFixtures.threeMF, format: .threeMF))
        preview.change { $0.orbit(40, 10, height: 300) }
        preview.zoom(2)
        preview.setPart(1, shown: false)
        preview.stale = "old"
        let camera = preview.viewpoint.camera
        preview.replace(try ModelScene(ModelReader.read(ModelFixtures.threeMF, format: .threeMF), gpu: .shared()), bytes: 1)
        XCTAssertEqual(preview.viewpoint.camera, camera)
        XCTAssertEqual(preview.hidden, [1])
        XCTAssertNil(preview.stale)
        preview.replace(try ModelScene(ModelReader.read(ModelFixtures.binarySTL, format: .stl), gpu: .shared()), bytes: 1)
        XCTAssertEqual(preview.hidden, [], "no such part any more")
    }

    private func pixels(_ preview: ModelPreview, _ change: (inout ModelLook) -> Void = { _ in }) throws -> (CGImage, [UInt8]) {
        var look = ModelLook()
        look.grid = false
        look.edges = false
        change(&look)
        let image = try XCTUnwrap(ModelRenderer.image(preview.scene, camera: preview.viewpoint.camera, look: look, width: 200, height: 200))
        return (image, [UInt8](try XCTUnwrap(image.dataProvider?.data) as Data))
    }

    func testThePictureHasThePartInTheMiddleInItsColours() throws {
        let solid = Model3D.Mesh(
            positions: ModelFixtures.box([10, 10, 10]).points.flatMap { [$0.x, $0.y, $0.z] }, indices: ModelFixtures.box([10, 10, 10]).triangles.flatMap { [$0.x, $0.y, $0.z] },
            color: ModelColor.pack(0.9, 0.1, 0.1))
        var model = Model3D(format: .step, unit: .millimeter)
        model.meshes = [solid]
        model.parts = [.init(name: "Box")]
        model.instances = [.init(mesh: 0, part: 0, transform: .identity)]
        let preview = try preview(model.finished(.standard))
        preview.aspect = 1
        preview.fit()
        func at(_ bytes: [UInt8], _ x: Int, _ y: Int) -> (r: Int, g: Int, b: Int) {
            let i = (y * 200 + x) * 4
            return (Int(bytes[i + 2]), Int(bytes[i + 1]), Int(bytes[i]))
        }
        let (_, light) = try pixels(preview)
        let middle = at(light, 100, 110)
        XCTAssertGreaterThan(middle.r, middle.g + 60, "red in the middle: \(middle)")
        XCTAssertEqual(at(light, 3, 3).r, 255, "the ground around it")
        // Three faces, three shades: its shape reads.
        XCTAssertGreaterThan(Set([at(light, 100, 60).r, at(light, 60, 130).r, at(light, 140, 130).r]).count, 2)
        let dark = try pixels(preview) {
            $0.ground = [0.1, 0.1, 0.12]
            $0.isDark = true
        }.1
        XCTAssertLessThan(at(dark, 3, 3).r, 40)
        XCTAssertGreaterThan(at(dark, 100, 110).r, 60)
        let wires = try pixels(preview) { $0.wireframe = true }.1
        XCTAssertGreaterThan(at(wires, 60, 130).g, 200, "a face seen through")
        XCTAssertNotEqual(light, try pixels(preview) { $0.edges = true }.1)
        XCTAssertNotEqual(light, try pixels(preview) { $0.grid = true }.1)
        XCTAssertEqual(Set(try pixels(preview) { $0.hidden = [0] }.1), [255], "nothing left to see")
    }
}
