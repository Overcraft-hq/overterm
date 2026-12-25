import Foundation

/// A model from the helper to the app: a line of facts as JSON, then every
/// array's bytes in order. The app takes nothing on trust — the helper read
/// a file from anywhere —: each length is checked against the bytes there
/// are, each index against its points.
package enum ModelWire {
    static let magic: UInt32 = 0x314D_544F

    private struct Facts: Codable {
        struct Mesh: Codable {
            var positions = 0
            var indices = 0
            var normals = 0
            var uvs = 0
            var vertexColors = 0
            var triangleColors = 0
            var edges = 0
            var color: UInt32?
            var texture: Int?
        }
        struct Instance: Codable {
            var mesh: Int
            var part: Int
            var transform: [Float]
            var color: UInt32?
        }
        struct Texture: Codable {
            var width: Int
            var height: Int
        }
        var format: ModelFormat
        var unit: ModelUnit?
        var up: Model3D.UpAxis
        var parts: [Model3D.Part]
        var meshes: [Mesh]
        var instances: [Instance]
        var textures: [Texture]
        var shells: Int?
        var notes: [String]
    }

    package static func encode(_ model: Model3D) throws -> Data {
        let facts = Facts(
            format: model.format, unit: model.unit, up: model.up, parts: model.parts,
            meshes: model.meshes.map {
                Facts.Mesh(
                    positions: $0.positions.count, indices: $0.indices.count, normals: $0.normals.count, uvs: $0.uvs.count, vertexColors: $0.vertexColors.count,
                    triangleColors: $0.triangleColors.count, edges: $0.edges.count, color: $0.color, texture: $0.texture)
            }, instances: model.instances.map { Facts.Instance(mesh: $0.mesh, part: $0.part, transform: $0.transform.columns, color: $0.color) },
            textures: model.textures.map { Facts.Texture(width: $0.width, height: $0.height) }, shells: model.shells, notes: model.notes)
        let json = try JSONEncoder().encode(facts)
        var out = Data()
        func append<T>(_ values: [T]) { values.withUnsafeBytes { out.append(contentsOf: $0) } }
        append([magic, UInt32(json.count)])
        out.append(json)
        for mesh in model.meshes {
            append(mesh.positions)
            append(mesh.indices)
            append(mesh.normals)
            append(mesh.uvs)
            append(mesh.vertexColors)
            append(mesh.triangleColors)
            append(mesh.edges)
        }
        for texture in model.textures { out.append(texture.rgba) }
        return out
    }

    private static let damaged = ModelError("The 3D reader's answer couldn't be read.")

    package static func decode(_ data: Data, limits: ModelLimits = .standard) throws -> Model3D {
        try data.withUnsafeBytes { bytes in
            var reader = ByteReader(bytes)
            guard reader.integer(UInt32.self) == magic, let length = reader.integer(UInt32.self), Int(length) <= reader.remaining else { throw damaged }
            let json = Data(bytes[reader.offset..<(reader.offset + Int(length))])
            _ = reader.skip(Int(length))
            guard let facts = try? JSONDecoder().decode(Facts.self, from: json) else { throw damaged }
            func take<T>(_ count: Int, _: T.Type) throws -> [T] {
                guard count >= 0, count <= reader.remaining / 4 else { throw damaged }
                let start = reader.offset
                _ = reader.skip(count * 4)
                return [T](unsafeUninitializedCapacity: count) { buffer, made in
                    if count > 0, let base = bytes.baseAddress { memcpy(buffer.baseAddress!, base + start, count * 4) }
                    made = count
                }
            }
            var model = Model3D(format: facts.format, unit: facts.unit, up: facts.up)
            model.parts = facts.parts
            model.shells = facts.shells
            model.notes = facts.notes
            for item in facts.meshes {
                var mesh = Model3D.Mesh()
                mesh.positions = try take(item.positions, Float.self)
                mesh.indices = try take(item.indices, UInt32.self)
                mesh.normals = try take(item.normals, Float.self)
                mesh.uvs = try take(item.uvs, Float.self)
                mesh.vertexColors = try take(item.vertexColors, UInt32.self)
                mesh.triangleColors = try take(item.triangleColors, UInt32.self)
                mesh.edges = try take(item.edges, UInt32.self)
                mesh.color = item.color
                mesh.texture = item.texture
                let vertices = mesh.vertexCount
                guard item.positions % 3 == 0, item.indices % 3 == 0, item.edges % 2 == 0, item.normals == 0 || item.normals == item.positions,
                    item.uvs == 0 || item.uvs == vertices * 2, item.vertexColors == 0 || item.vertexColors == vertices,
                    item.triangleColors == 0 || item.triangleColors == mesh.triangleCount, item.texture.map({ facts.textures.indices.contains($0) && item.uvs > 0 }) ?? true,
                    (mesh.indices.max() ?? 0) < max(vertices, 1), (mesh.edges.max() ?? 0) < max(vertices, 1), vertices > 0 || mesh.indices.isEmpty && mesh.edges.isEmpty
                else { throw damaged }
                model.meshes.append(mesh)
            }
            for item in facts.instances {
                guard facts.meshes.indices.contains(item.mesh), facts.parts.indices.contains(item.part), item.transform.count == 16 else { throw damaged }
                model.instances.append(.init(mesh: item.mesh, part: item.part, transform: Transform(columns: item.transform), color: item.color))
            }
            guard model.instances.count <= limits.instances else { throw damaged }
            for item in facts.textures {
                guard item.width > 0, item.height > 0, item.width <= limits.texturePixels, item.height <= limits.texturePixels, item.width * item.height * 4 <= reader.remaining
                else { throw damaged }
                let size = item.width * item.height * 4
                model.textures.append(.init(width: item.width, height: item.height, rgba: Data(bytes[reader.offset..<(reader.offset + size)])))
                _ = reader.skip(size)
            }
            try limits.check(triangles: model.triangleCount)
            return model
        }
    }
}
