import Foundation

/// Wavefront OBJ, with its MTL's colours and pictures. No units; Y is up, as
/// most programs write it.
package enum OBJReader {
    struct Material {
        var color: UInt32?
        var picture: String?
    }

    /// One mesh in the making: an object's (`o`, else `g`) faces of one material.
    private struct Building {
        var mesh = Model3D.Mesh()
        var part = 0
        var material: String?
        /// A corner's place/picture/normal, already written.
        var known: [Corner: UInt32] = [:]
        var hasNormals = true
        var hasUVs = true
        var hasColors = false
    }

    private struct Corner: Hashable {
        var v: Int
        var t: Int
        var n: Int
    }

    package static func read(
        _ bytes: UnsafeRawBufferPointer, siblings: SiblingFiles = SiblingFiles(of: nil), limits: ModelLimits = .standard, picture: ModelPictureDecoder? = nil
    ) throws -> Model3D {
        var model = Model3D(format: .obj, up: .y)
        var places: [Float] = []
        var colors: [UInt32] = []
        var normals: [Float] = []
        var uvs: [Float] = []
        var materials: [String: Material] = [:]
        var shelf = PictureShelf(limits: limits, decode: picture)
        var libraries = 0
        var building: [Building] = []
        /// The mesh faces go to now, by part and material.
        var current: Int?
        var byKey: [String: Int] = [:]
        var part = 0
        var material: String?
        var named = false
        var total = 0
        var reader = ByteReader(bytes)
        var corners: [Corner] = []
        model.parts = [.init(name: "")]
        // A binary object file is a `.obj` too.
        guard !bytes.prefix(1024).contains(0) else { throw ModelError("This isn't a Wavefront OBJ file: it isn't text.") }

        func index(_ word: UnsafeRawBufferPointer, _ count: Int) throws -> Int {
            // 1 is the first; -1 the last so far.
            guard let value = ByteReader.integer(word), value != 0 else { throw ModelError("This OBJ file is damaged: a face's corner isn't a number.") }
            let index = value > 0 ? value - 1 : count + value
            guard index >= 0, index < count else { throw ModelError("This OBJ file is damaged: a face names a point that isn't there.") }
            return index
        }

        while !reader.isAtEnd {
            defer { reader.skipLine() }
            guard let word = reader.word() else { continue }
            if word.says("v") {
                guard let x = reader.number().flatMap(Float.init(coordinate:)), let y = reader.number().flatMap(Float.init(coordinate:)),
                    let z = reader.number().flatMap(Float.init(coordinate:))
                else { throw ModelError("This OBJ file is damaged: a point's place isn't a number.") }
                places += [x, y, z]
                try limits.check(vertices: places.count / 3)
                // x y z r g b, as scanners write it (x y z w has one more, not three).
                if let r = reader.number(), let g = reader.number(), let b = reader.number() {
                    if colors.isEmpty { colors = [UInt32](repeating: ModelColor.pack(0.8, 0.8, 0.8), count: places.count / 3 - 1) }
                    colors.append(ModelColor.pack(r, g, b))
                } else if !colors.isEmpty {
                    colors.append(ModelColor.pack(0.8, 0.8, 0.8))
                }
            } else if word.says("vn") {
                for _ in 0..<3 { normals.append(reader.number().flatMap(Float.init(coordinate:)) ?? 0) }
                try limits.check(vertices: normals.count / 3)
            } else if word.says("vt") {
                // Its first line is the picture's bottom one.
                let u = reader.number().flatMap(Float.init(coordinate:)) ?? 0
                let v = reader.number().flatMap(Float.init(coordinate:)) ?? 0
                uvs += [u, 1 - v]
                try limits.check(vertices: uvs.count / 2)
            } else if word.says("f") {
                corners.removeAll(keepingCapacity: true)
                while let corner = reader.word() {
                    if corner[0] == 0x23 { break }
                    let fields = corner.split(separator: 0x2F, omittingEmptySubsequences: false).map { UnsafeRawBufferPointer(rebasing: $0) }
                    let v = try index(fields[0], places.count / 3)
                    let t = fields.count > 1 && !fields[1].isEmpty ? try index(fields[1], uvs.count / 2) : -1
                    let n = fields.count > 2 && !fields[2].isEmpty ? try index(fields[2], normals.count / 3) : -1
                    corners.append(Corner(v: v, t: t, n: n))
                }
                guard corners.count >= 3 else { continue }
                total += corners.count - 2
                try limits.check(triangles: total)
                if current == nil {
                    let key = "\(part)\u{0}\(material ?? "")"
                    if let found = byKey[key] {
                        current = found
                    } else {
                        guard building.count < limits.instances else { throw ModelError("Too many bodies to show here: more than \(ModelLimits.grouped(limits.instances)).") }
                        byKey[key] = building.count
                        current = building.count
                        building.append(Building(part: part, material: material))
                    }
                }
                let at = current ?? 0
                let written = corners.map { corner -> UInt32 in
                    if let found = building[at].known[corner] { return found }
                    let new = UInt32(building[at].mesh.vertexCount)
                    building[at].known[corner] = new
                    building[at].mesh.positions += places[(corner.v * 3)..<(corner.v * 3 + 3)]
                    if corner.n >= 0 { building[at].mesh.normals += normals[(corner.n * 3)..<(corner.n * 3 + 3)] } else { building[at].hasNormals = false }
                    if corner.t >= 0 { building[at].mesh.uvs += uvs[(corner.t * 2)..<(corner.t * 2 + 2)] } else { building[at].hasUVs = false }
                    if corner.v < colors.count {
                        building[at].hasColors = true
                        building[at].mesh.vertexColors.append(colors[corner.v])
                    }
                    return new
                }
                if corners.count == 3 {
                    building[at].mesh.indices += written
                } else {
                    let cut = MeshTools.triangulate(corners.map { SIMD3(places[$0.v * 3], places[$0.v * 3 + 1], places[$0.v * 3 + 2]) })
                    for (a, b, c) in cut { building[at].mesh.indices += [written[a], written[b], written[c]] }
                }
            } else if word.says("o") || word.says("g") {
                // Groups name parts only in a file with no objects.
                if word.says("o") { named = true } else if named { continue }
                let name = reader.restOfLine()
                reader.offset -= reader.offset > 0 ? 1 : 0
                if let found = model.parts.firstIndex(where: { $0.name == name }) {
                    part = found
                } else {
                    guard model.parts.count <= limits.parts else { throw ModelError("Too many parts to show here: more than \(ModelLimits.grouped(limits.parts)).") }
                    part = model.parts.count
                    model.parts.append(.init(name: name))
                }
                current = nil
            } else if word.says("usemtl") {
                material = reader.restOfLine()
                reader.offset -= reader.offset > 0 ? 1 : 0
                current = nil
            } else if word.says("mtllib") {
                let name = reader.restOfLine()
                reader.offset -= reader.offset > 0 ? 1 : 0
                libraries += 1
                guard libraries <= 16 else { continue }
                do {
                    let data = try siblings.read(name, atMost: 8 << 20)
                    data.withUnsafeBytes { Self.materials($0, into: &materials) }
                } catch .outside {
                    model.note("Its materials are outside its folder, so they weren't read.")
                } catch {
                    model.note("Its materials (\(name.prefix(80))) weren't found beside it.")
                }
            }
        }
        guard total > 0 else {
            throw ModelError(places.isEmpty ? "This isn't a Wavefront OBJ file: it has no points." : "Nothing to show: this OBJ file has points but no faces.")
        }
        for var item in building {
            if !item.hasNormals { item.mesh.normals = [] }
            if !item.hasUVs { item.mesh.uvs = [] }
            if !item.hasColors { item.mesh.vertexColors = [] }
            if let material = item.material.flatMap({ materials[$0] }) {
                item.mesh.color = material.color
                if let name = material.picture, item.hasUVs {
                    item.mesh.texture = shelf.add(name) { try? siblings.read(name, atMost: 64 << 20) }
                    if item.mesh.texture != nil { item.mesh.color = nil } else { model.note("A picture it is covered with couldn't be read.") }
                }
            }
            model.instances.append(.init(mesh: model.meshes.count, part: item.part))
            model.meshes.append(item.mesh)
        }
        model.textures = shelf.textures
        return try model.finished(limits, countingShells: Set(model.instances.map(\.part)).count == 1)
    }

    static func materials(_ bytes: UnsafeRawBufferPointer, into materials: inout [String: Material]) {
        var reader = ByteReader(bytes)
        var name: String?
        while !reader.isAtEnd {
            guard let word = reader.word() else {
                reader.skipLine()
                continue
            }
            if word.says("newmtl") {
                guard materials.count < 10_000 else { return }
                name = reader.restOfLine()
                if let name { materials[name] = Material() }
                continue
            }
            if let name {
                if word.says("kd"), let r = reader.number(), let g = reader.number(), let b = reader.number() {
                    materials[name]?.color = ModelColor.pack(r, g, b)
                } else if word.says("map_kd") {
                    // Its options come first; the file's name is the last word.
                    let line = reader.restOfLine()
                    materials[name]?.picture = line.hasPrefix("-") ? line.split(separator: " ").last.map(String.init) : line
                    continue
                }
            }
            reader.skipLine()
        }
    }
}
