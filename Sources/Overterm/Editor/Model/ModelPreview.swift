import AppKit
import Combine
import OvertermModelKit
import simd

/// Where a preview is looked at from: apart from the rest of its state, so
/// a drag redraws the picture and its axes, not the toolbar and the list.
@MainActor
package final class ModelViewpoint: ObservableObject {
    @Published package var camera = ModelCamera()
}

/// One 3D file's preview: what was read, how it is looked at, what is hidden
/// — kept while the file is written again and read again.
@MainActor
package final class ModelPreview: ObservableObject {
    @Published package private(set) var scene: ModelScene
    /// Why what shows is not what the file is now; nil while it is.
    @Published package var stale: String?
    @Published package var hidden: Set<Int> = []
    @Published package var showsEdges: Bool
    @Published package var wireframe = false
    @Published package var showsGrid = true
    @Published package var showsParts: Bool
    /// The file's size, for the line under it.
    package private(set) var bytes: Int64
    package let viewpoint = ModelViewpoint()
    /// The view's width over its height, as last laid out: what Fit needs.
    package var aspect: Float = 1.5
    /// Looked at by hand: a view that only opened is fitted again when its
    /// size settles.
    package private(set) var touched = false
    /// As Fit left it: a view made wider or narrower fits it again.
    private var isFitted = true

    package init(scene: ModelScene, bytes: Int64) {
        self.scene = scene
        self.bytes = bytes
        showsEdges = scene.isPlainlyEdged
        showsParts = scene.parts.count > 1
        fit()
        touched = false
    }

    /// `url` read by the helper and handed to the GPU, off the main thread.
    package static func read(_ url: URL, format: ModelFormat) async -> Result<(scene: ModelScene, bytes: Int64), ModelError> {
        do {
            let path = url.resolvingSymlinksInPath()
            let bytes = (try? FileManager.default.attributesOfItem(atPath: path.path))?[.size] as? Int64 ?? 0
            let model = try await ModelFileReader.read(path, format: format)
            return .success((try await upload(model), bytes))
        } catch let error as ModelError {
            return .failure(error)
        } catch {
            return .failure(ModelError("The file can't be read."))
        }
    }

    private nonisolated static func upload(_ model: Model3D) async throws -> ModelScene {
        try await Task.detached(priority: .userInitiated) { try ModelScene(model, gpu: .shared()) }.value
    }

    /// The file as it was written again: the camera stays where it was, and
    /// so does what was hidden, by its name and place in the list.
    package func replace(_ new: ModelScene, bytes: Int64) {
        let old = scene
        let kept = hidden.filter { new.parts.indices.contains($0) && new.parts[$0].name == old.parts[$0].name }
        if old.parts.count <= 1, new.parts.count > 1 { showsParts = true }
        self.bytes = bytes
        hidden = kept
        stale = nil
        scene = new
        if !touched { fit(byHand: false) }
    }

    package func fit(byHand: Bool = true) {
        viewpoint.camera.fit(scene.standing(scene.bounds(without: hidden)), aspect: aspect)
        if byHand { touched = true }
        isFitted = true
    }

    package func look(from view: ModelCamera.View) {
        viewpoint.camera.look(from: view)
        fit()
    }

    package func toggleProjection() {
        viewpoint.camera.isOrthographic.toggle()
        touched = true
    }

    package func change(_ change: (inout ModelCamera) -> Void) {
        var camera = viewpoint.camera
        change(&camera)
        guard camera != viewpoint.camera else { return }
        viewpoint.camera = camera
        touched = true
        isFitted = false
    }

    package func zoom(_ factor: Float, at point: SIMD2<Float> = .zero) {
        let radius = length(scene.bounds.size) / 2
        change { $0.zoom(factor, at: point, within: radius) }
    }

    package func laidOut(aspect new: Float) {
        guard new.isFinite, new > 0, abs(new - aspect) > 0.001 else { return }
        aspect = new
        if isFitted { fit(byHand: false) }
    }

    package func setPart(_ part: Int, shown: Bool) {
        if shown { hidden.remove(part) } else { hidden.insert(part) }
    }

    /// Alone, or — alone already — all of them again.
    package func showOnly(_ part: Int) {
        let others = Set(scene.parts.indices).subtracting([part])
        hidden = hidden == others ? [] : others
    }

    package func look(_ theme: ChromeTheme) -> ModelLook {
        var look = ModelLook()
        look.hidden = hidden
        look.edges = showsEdges
        look.wireframe = wireframe
        look.grid = showsGrid
        look.isDark = theme.isDark
        if let ground = theme.termNS.usingColorSpace(.sRGB) {
            look.ground = SIMD3(Float(ground.redComponent), Float(ground.greenComponent), Float(ground.blueComponent))
        }
        return look
    }

    // MARK: In words

    /// A part's name as the list says it: the file's, or its number; two of
    /// one name numbered.
    package static func names(_ parts: [Model3D.Part]) -> [String] {
        let trimmed = parts.map { $0.name.trimmingCharacters(in: .whitespacesAndNewlines) }
        let counts = Dictionary(trimmed.map { ($0, 1) }, uniquingKeysWith: +)
        var seen: [String: Int] = [:]
        return trimmed.enumerated().map { index, name in
            if name.isEmpty { return "Part \(index + 1)" }
            guard counts[name, default: 1] > 1 else { return name }
            seen[name, default: 0] += 1
            return "\(name) (\(seen[name, default: 1]))"
        }
    }

    /// A length as it is said: "40", "12.5", "0.0125".
    package static func measure(_ value: Float) -> String {
        let value = Double(value)
        guard value.isFinite else { return "–" }
        if value == 0 { return "0" }
        let size = abs(value)
        if size >= 1e7 || size < 1e-4 { return String(format: "%.3g", value) }
        let places = size >= 1000 ? 0 : size >= 1 ? 2 : 4
        var text = String(format: "%.\(places)f", value)
        if text.contains(".") {
            while text.hasSuffix("0") { text.removeLast() }
            if text.hasSuffix(".") { text.removeLast() }
        }
        guard size >= 10_000, let whole = Int(text) else { return text }
        return ModelLimits.grouped(whole)
    }

    private var size: SIMD3<Float> { scene.bounds(without: hidden).size }

    package var dimensions: String {
        "\(Self.measure(size.x)) × \(Self.measure(size.y)) × \(Self.measure(size.z)) \((scene.unit ?? .millimeter).symbol)"
    }

    private var bodies: String {
        if let shells = scene.shells { return shells == 1 ? "1 body" : "\(ModelLimits.grouped(shells)) separate bodies" }
        let count = scene.parts.count
        let shown = count - hidden.count
        let all = count == 1 ? "1 body" : "\(ModelLimits.grouped(count)) bodies"
        return hidden.isEmpty ? all : "\(ModelLimits.grouped(shown)) of \(all) shown"
    }

    private var triangles: String {
        let shown = scene.parts.indices.reduce(0) { hidden.contains($1) ? $0 : $0 + scene.parts[$1].triangles }
        return shown == 1 ? "1 triangle" : "\(ModelLimits.grouped(shown)) triangles"
    }

    /// The line under it.
    package var status: String {
        var facts = [dimensions]
        if scene.unit == nil { facts[0] += " (\(scene.format.name) says no unit: taken as mm)" }
        facts += [triangles, bodies]
        if showsGrid { facts.append("grid \(Self.measure(ModelRenderer.gridStep(scene))) \((scene.unit ?? .millimeter).symbol)") }
        facts.append(FileViewKind.byteSize(bytes))
        return facts.joined(separator: " — ")
    }

    /// The picture as VoiceOver says it.
    package func spoken(_ name: String) -> String {
        let unit = scene.unit ?? .millimeter
        let units = unit == .inch ? "inches" : unit == .foot ? "feet" : "\(unit.rawValue)s"
        var words = ["3D model \(name)", "\(Self.measure(size.x)) by \(Self.measure(size.y)) by \(Self.measure(size.z)) \(units)"]
        if scene.unit == nil { words.append("the file says no unit") }
        words += [triangles, bodies, viewpoint.camera.words]
        if let stale { words.append(stale) }
        return words.joined(separator: ", ")
    }

    /// What a check reads.
    package var summary: String {
        "model \(scene.format.rawValue) \(scene.triangles) triangles \(scene.parts.count) parts"
    }
}
