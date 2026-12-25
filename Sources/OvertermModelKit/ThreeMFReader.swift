import Foundation

/// 3MF: a zip whose model is XML — the core specification (units, objects,
/// components, the build's items with their transforms, base materials), its
/// materials extension's colour groups, its production extension's models in
/// several files (Bambu Studio's and OrcaSlicer's), and what those slicers
/// and PrusaSlicer say beside it: parts' names, filaments' colours, which
/// parts are only modifiers.
package enum ThreeMFReader {
    private struct Object {
        var name = ""
        var mesh: Int?
        var components: [Component] = []
        /// Its default property: a group and a colour in it.
        var color: UInt32?
        /// Not a part of the model: a support.
        var isSupport = false
    }

    private struct Component {
        var path: String
        var object: Int
        var transform: Transform
    }

    private struct Key: Hashable {
        var path: String
        var object: Int
    }

    /// What a slicer's own settings say of an object or a part of it.
    private struct Named {
        var name: String?
        var extruder: Int?
        var isModifier = false
        /// Prusa's: the triangles of the object's one mesh that are this part.
        var triangles: ClosedRange<Int>?
    }

    private final class State {
        let zip: ZipArchive
        let limits: ModelLimits
        var model = Model3D(format: .threeMF, unit: .millimeter)
        var objects: [Key: Object] = [:]
        var read: Set<String> = []
        var items: [Component] = []
        var vertices = 0
        var triangles = 0
        var drawn = 0
        var filaments: [UInt32] = []
        /// By object, and by object and part.
        var settings: [Int: Named] = [:]
        var partSettings: [Int: [Int: Named]] = [:]
        var volumes: [Int: [Named]] = [:]
        var skipped = 0

        init(zip: ZipArchive, limits: ModelLimits) {
            self.zip = zip
            self.limits = limits
        }
    }

    package static func read(_ data: Data, limits: ModelLimits = .standard) throws -> Model3D {
        guard data.starts(with: [0x50, 0x4B]) else { throw ModelError("This isn't a 3MF file: it isn't a zip.") }
        let state = State(zip: try ZipArchive(data, limits: limits), limits: limits)
        let root = try startPart(state.zip)
        try readSettings(state)
        try readModel(root, isRoot: true, state)
        // A file with no build still has its objects.
        if state.items.isEmpty {
            let used = Set(state.objects.values.flatMap { $0.components.map { Key(path: $0.path, object: $0.object) } })
            state.items = state.objects.keys.filter { !used.contains($0) }.sorted { ($0.path, $0.object) < ($1.path, $1.object) }
                .map { Component(path: $0.path, object: $0.object, transform: .identity) }
        }
        for item in state.items {
            let key = Key(path: item.path, object: item.object)
            guard let object = try object(key, state) else { throw ModelError("This 3MF file is damaged: it builds an object that isn't there.") }
            if object.isSupport { continue }
            let settings = state.settings[item.object]
            if let mesh = object.mesh {
                try place(mesh, item.transform, name: settings?.name ?? object.name, color: color(settings?.extruder, state) ?? object.color, volumes: state.volumes[item.object], state)
            } else {
                // Each of its components a part of its own in the list.
                let title = settings?.name ?? object.name
                for component in object.components {
                    let named = state.partSettings[item.object]?[component.object]
                    if named?.isModifier == true {
                        state.skipped += 1
                        continue
                    }
                    let key = Key(path: component.path, object: component.object)
                    let inner = try Self.object(key, state)
                    let own = named?.name ?? inner?.name ?? ""
                    let name = own.isEmpty || own == title ? title : title.isEmpty || object.components.count == 1 ? own : "\(title) — \(own)"
                    let part = state.model.parts.count
                    state.model.parts.append(.init(name: name))
                    let extruder = named?.extruder.flatMap { $0 > 0 ? $0 : nil } ?? settings?.extruder
                    try expand(component, item.transform, part: part, color: color(extruder, state) ?? object.color, depth: 1, state)
                }
            }
        }
        if state.skipped > 0 {
            state.model.note(state.skipped == 1 ? "1 modifier, which isn't part of the model, isn't shown." : "\(state.skipped) modifiers, which aren't part of the model, aren't shown.")
        }
        return try state.model.finished(limits)
    }

    private static func color(_ extruder: Int?, _ state: State) -> UInt32? {
        guard let extruder, extruder > 0, extruder <= state.filaments.count else { return nil }
        return state.filaments[extruder - 1]
    }

    private static func place(_ mesh: Int, _ transform: Transform, name: String, color: UInt32?, volumes: [Named]?, _ state: State) throws {
        // Prusa's parts are runs of one mesh's triangles.
        guard let volumes, volumes.count > 1, volumes.allSatisfy({ $0.triangles.map { $0.upperBound < state.model.meshes[mesh].triangleCount } ?? false }) else {
            let part = state.model.parts.count
            state.model.parts.append(.init(name: volumes?.first?.name ?? name))
            try draw(mesh, transform, part: part, color: color, state)
            return
        }
        let whole = state.model.meshes[mesh]
        for volume in volumes {
            guard let range = volume.triangles else { continue }
            if volume.isModifier {
                state.skipped += 1
                continue
            }
            var piece = Model3D.Mesh()
            piece.color = whole.color
            var map: [UInt32: UInt32] = [:]
            for index in whole.indices[(range.lowerBound * 3)..<((range.upperBound + 1) * 3)] {
                if let known = map[index] {
                    piece.indices.append(known)
                } else {
                    guard Int(index) < whole.vertexCount else { throw missingPoint }
                    let new = UInt32(piece.vertexCount)
                    map[index] = new
                    piece.positions += whole.positions[(Int(index) * 3)..<(Int(index) * 3 + 3)]
                    piece.indices.append(new)
                }
            }
            if !whole.triangleColors.isEmpty { piece.triangleColors = Array(whole.triangleColors[range]) }
            let part = state.model.parts.count
            state.model.parts.append(.init(name: volume.name ?? name))
            state.model.meshes.append(piece)
            let extruder = volume.extruder.flatMap { $0 > 0 ? $0 : nil }
            try draw(state.model.meshes.count - 1, transform, part: part, color: Self.color(extruder, state) ?? color, state)
        }
    }

    private static let missingPoint = ModelError("This 3MF file is damaged: a triangle names a point that isn't there.")

    /// `component` and what it is made of, at `outer`. An object made of two
    /// of another made of two of another… is small in the file and endless on
    /// the screen: counted as it grows.
    private static func expand(_ component: Component, _ outer: Transform, part: Int, color: UInt32?, depth: Int, _ state: State) throws {
        guard depth <= 32 else { throw ModelError("This 3MF file nests its objects too deep to show, or in a circle.") }
        guard let object = try object(Key(path: component.path, object: component.object), state) else {
            throw ModelError("This 3MF file is damaged: an object is made of one that isn't there.")
        }
        guard !object.isSupport else { return }
        let transform = outer.after(component.transform)
        if let mesh = object.mesh { try draw(mesh, transform, part: part, color: color ?? object.color, state) }
        for inner in object.components {
            state.drawn += 1
            guard state.drawn <= state.limits.instances * 4 else { throw tooMany(state.limits) }
            try expand(inner, transform, part: part, color: color ?? object.color, depth: depth + 1, state)
        }
    }

    private static func tooMany(_ limits: ModelLimits) -> ModelError {
        ModelError("Too many bodies to show here: more than \(ModelLimits.grouped(limits.instances)).")
    }

    private static func draw(_ mesh: Int, _ transform: Transform, part: Int, color: UInt32?, _ state: State) throws {
        guard state.model.instances.count < state.limits.instances else { throw tooMany(state.limits) }
        state.triangles += state.model.meshes[mesh].triangleCount
        try state.limits.check(triangles: state.triangles)
        state.model.instances.append(.init(mesh: mesh, part: part, transform: transform, color: color))
    }

    private static func object(_ key: Key, _ state: State) throws -> Object? {
        if !state.read.contains(key.path) { try readModel(key.path, isRoot: false, state) }
        return state.objects[key]
    }

    // MARK: The package

    private static func startPart(_ zip: ZipArchive) throws -> String {
        if let data = try zip.file("_rels/.rels", atMost: 4 << 20) {
            let target = try data.withUnsafeBytes { bytes -> String? in
                var xml = try XMLScanner(bytes, maxDepth: 16)
                while true {
                    switch try xml.next() {
                    case .end: return nil
                    case .open where xml.name.says("relationship"):
                        if xml.string("type")?.hasSuffix("/3dmodel") == true, let target = xml.string("target") { return target }
                    default: break
                    }
                }
            }
            if let target, zip.contains(target) { return normal(target) }
        }
        if zip.contains("3D/3dmodel.model") { return normal("3D/3dmodel.model") }
        if let name = zip.names.filter({ $0.hasSuffix(".model") }).min() { return name }
        throw ModelError("This isn't a 3MF file: its zip holds no model.")
    }

    private static func normal(_ path: String) -> String { path.drop { $0 == "/" }.lowercased() }

    // MARK: A model file

    private static func readModel(_ path: String, isRoot: Bool, _ state: State) throws {
        state.read.insert(path)
        guard let data = try state.zip.file(path) else { return }
        try data.withUnsafeBytes { bytes in
            var xml = try XMLScanner(bytes, maxDepth: state.limits.xmlDepth)
            /// A property group's colours, by its id.
            var groups: [Int: [UInt32]] = [:]
            var group: Int?
            var object: Int?
            var building = false
            var sawModel = false
            loop: while true {
                switch try xml.next() {
                case .end: break loop
                case .close:
                    if xml.name.says("object") { object = nil }
                    if xml.name.says("build") { building = false }
                case .open:
                    let name = xml.name
                    if name.says("model") {
                        sawModel = true
                        if isRoot, let unit = xml.string("unit") { state.model.unit = ModelUnit(rawValue: unit) ?? .millimeter }
                    } else if name.says("basematerials") || name.says("colorgroup") {
                        group = xml.integer("id")
                        if let group { groups[group] = [] }
                    } else if name.says("base") {
                        if let group { groups[group]?.append(xml.string("displaycolor").flatMap { ModelColor.hex($0) } ?? 0) }
                    } else if name.says("color") {
                        if let group { groups[group]?.append(xml.string("color").flatMap { ModelColor.hex($0) } ?? 0) }
                    } else if name.says("object") {
                        guard let id = xml.integer("id") else { throw ModelError("This 3MF file is damaged: an object has no number.") }
                        guard state.objects.count < 100_000 else { throw tooMany(state.limits) }
                        object = id
                        var made = Object(name: String((xml.string("name") ?? "").prefix(200)))
                        let kind = xml.string("type")?.lowercased()
                        made.isSupport = kind == "support" || kind == "solidsupport"
                        if let pid = xml.integer("pid"), let colors = groups[pid], let index = xml.integer("pindex"), colors.indices.contains(index), colors[index] != 0 {
                            made.color = colors[index]
                        }
                        state.objects[Key(path: path, object: id)] = made
                    } else if name.says("mesh"), let object {
                        let mesh = try readMesh(&xml, groups, state)
                        state.objects[Key(path: path, object: object)]?.mesh = state.model.meshes.count
                        state.model.meshes.append(mesh)
                    } else if name.says("component"), let object {
                        guard let inner = xml.integer("objectid") else { throw ModelError("This 3MF file is damaged: an object is made of one that isn't there.") }
                        let from = xml.string("path").map(normal) ?? path
                        state.objects[Key(path: path, object: object)]?.components.append(Component(path: from, object: inner, transform: try transform(xml.string("transform"))))
                    } else if name.says("build") {
                        building = isRoot
                    } else if name.says("item"), building {
                        guard let id = xml.integer("objectid") else { throw ModelError("This 3MF file is damaged: it builds an object that isn't there.") }
                        guard state.items.count < state.limits.instances else { throw tooMany(state.limits) }
                        let from = xml.string("path").map(normal) ?? path
                        state.items.append(Component(path: from, object: id, transform: try transform(xml.string("transform"))))
                    }
                }
            }
            guard sawModel else { throw ModelError("This isn't a 3MF file: its model isn't one.") }
        }
    }

    /// Row vectors in the file (`m00 m01 m02 m10 …`), so its rows are our columns.
    private static func transform(_ text: String?) throws -> Transform {
        guard let text else { return .identity }
        let values = text.split(whereSeparator: \.isWhitespace).compactMap { Float($0) }
        guard values.count == 12, values.allSatisfy(\.isFinite) else { throw ModelError("This 3MF file is damaged: a body's place can't be read.") }
        return Transform(columns: [
            values[0], values[1], values[2], 0, values[3], values[4], values[5], 0, values[6], values[7], values[8], 0, values[9], values[10], values[11], 1,
        ])
    }

    private static func readMesh(_ xml: inout XMLScanner, _ groups: [Int: [UInt32]], _ state: State) throws -> Model3D.Mesh {
        var mesh = Model3D.Mesh()
        let outside = xml.depth - 1
        while xml.depth > outside {
            guard try xml.next() == .open else { continue }
            let name = xml.name
            if name.says("vertex") {
                guard let x = xml.number("x").flatMap(Float.init(coordinate:)), let y = xml.number("y").flatMap(Float.init(coordinate:)),
                    let z = xml.number("z").flatMap(Float.init(coordinate:))
                else { throw ModelError("This 3MF file is damaged: a point's place isn't a number.") }
                mesh.positions.append(x)
                mesh.positions.append(y)
                mesh.positions.append(z)
                state.vertices += 1
                if state.vertices & 0xFFF == 0 { try state.limits.check(vertices: state.vertices) }
            } else if name.says("triangle") {
                guard let a = xml.integer("v1"), let b = xml.integer("v2"), let c = xml.integer("v3"), a >= 0, b >= 0, c >= 0,
                    let a = UInt32(exactly: a), let b = UInt32(exactly: b), let c = UInt32(exactly: c)
                else { throw missingPoint }
                mesh.indices.append(a)
                mesh.indices.append(b)
                mesh.indices.append(c)
                if mesh.indices.count & 0xFFF == 0 { try state.limits.check(triangles: mesh.triangleCount) }
                // A colour a corner is drawn as its first: the whole triangle's.
                if let pid = xml.integer("pid"), let colors = groups[pid], let index = xml.integer("p1"), colors.indices.contains(index), colors[index] != 0 {
                    if mesh.triangleColors.count < mesh.triangleCount - 1 {
                        mesh.triangleColors += [UInt32](repeating: 0, count: mesh.triangleCount - 1 - mesh.triangleColors.count)
                    }
                    mesh.triangleColors.append(colors[index])
                }
            }
        }
        if !mesh.triangleColors.isEmpty, mesh.triangleColors.count < mesh.triangleCount {
            mesh.triangleColors += [UInt32](repeating: 0, count: mesh.triangleCount - mesh.triangleColors.count)
        }
        return mesh
    }

    // MARK: The slicers' own

    /// Names, colours and modifiers, where a slicer wrote them; one that can't
    /// be read is as if it weren't there.
    private static func readSettings(_ state: State) throws {
        // Bambu Studio and OrcaSlicer.
        if let data = try? state.zip.file("Metadata/project_settings.config", atMost: 16 << 20),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let colors = object["filament_colour"] as? [String]
        {
            state.filaments = colors.prefix(256).map { ModelColor.hex($0) ?? ModelColor.pack(0.7, 0.7, 0.7) }
        } else if let data = try? state.zip.file("Metadata/Slic3r_PE.config", atMost: 16 << 20) {
            // PrusaSlicer: "; extruder_colour = #FF8000;…", a line's own ones empty.
            var found: [String: [String]] = [:]
            for line in String(decoding: data, as: UTF8.self).split(separator: "\n") {
                let parts = line.split(separator: "=", maxSplits: 1).enumerated().map {
                    // The value's own quotes and semicolons say which are empty.
                    $1.trimmingCharacters(in: CharacterSet(charactersIn: $0 == 0 ? "; \r" : " \r"))
                }
                if parts.count == 2, parts[0] == "extruder_colour" || parts[0] == "filament_colour" {
                    found[parts[0]] = parts[1].split(separator: ";", omittingEmptySubsequences: false).map { $0.trimmingCharacters(in: CharacterSet(charactersIn: "\" ")) }
                }
            }
            let own = found["extruder_colour"] ?? [], filament = found["filament_colour"] ?? []
            state.filaments = (0..<min(max(own.count, filament.count), 256)).map { index in
                (own.indices.contains(index) ? ModelColor.hex(own[index]) : nil) ?? (filament.indices.contains(index) ? ModelColor.hex(filament[index]) : nil)
                    ?? ModelColor.pack(0.7, 0.7, 0.7)
            }
        }
        for name in ["Metadata/model_settings.config", "Metadata/Slic3r_PE_model.config"] {
            guard let data = try? state.zip.file(name, atMost: 64 << 20) else { continue }
            try? data.withUnsafeBytes { try readObjectSettings($0, state) }
        }
    }

    private static func readObjectSettings(_ bytes: UnsafeRawBufferPointer, _ state: State) throws {
        var xml = try XMLScanner(bytes, maxDepth: 16)
        var object: Int?
        var part: Int?
        var volume = false
        func change(_ change: (inout Named) -> Void) {
            guard let object else { return }
            if let part {
                change(&state.partSettings[object, default: [:]][part, default: Named()])
            } else if volume {
                let last = state.volumes[object, default: []].count - 1
                if last >= 0 { change(&state.volumes[object]![last]) }
            } else {
                change(&state.settings[object, default: Named()])
            }
        }
        while true {
            switch try xml.next() {
            case .end: return
            case .close:
                if xml.name.says("object") { object = nil }
                if xml.name.says("part") { part = nil }
                if xml.name.says("volume") { volume = false }
            case .open:
                if xml.name.says("object") {
                    object = xml.integer("id")
                } else if xml.name.says("part") {
                    part = xml.integer("id")
                    let kind = xml.string("subtype") ?? "normal_part"
                    change { $0.isModifier = kind != "normal_part" }
                } else if xml.name.says("volume"), let object {
                    volume = true
                    var named = Named()
                    if let first = xml.integer("firstid"), let last = xml.integer("lastid"), first >= 0, last >= first { named.triangles = first...last }
                    if state.volumes[object, default: []].count < state.limits.parts { state.volumes[object, default: []].append(named) }
                } else if xml.name.says("metadata"), let value = xml.string("value") {
                    switch xml.string("key") {
                    case "name": change { $0.name = String(value.prefix(200)) }
                    case "extruder": change { $0.extruder = Int(value) }
                    case "modifier" where value == "1": change { $0.isModifier = true }
                    case "volume_type" where value != "ModelPart": change { $0.isModifier = true }
                    default: break
                    }
                }
            }
        }
    }
}
