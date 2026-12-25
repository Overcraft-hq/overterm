import Foundation

/// glTF 2.0, as JSON beside its buffers or as one GLB: the scene's nodes, their
/// meshes' triangles, base colours and pictures. As it stands — no animation,
/// no skin moved. In metres, Y up, always.
package enum GLTFReader {
    private struct Document: Decodable {
        struct Asset: Decodable { var version: String? }
        struct Scene: Decodable { var nodes: [Int]? }
        struct Node: Decodable {
            var name: String?
            var children: [Int]?
            var mesh: Int?
            var matrix: [Double]?
            var translation: [Double]?
            var rotation: [Double]?
            var scale: [Double]?
        }
        struct Mesh: Decodable {
            var name: String?
            var primitives: [Primitive]?
        }
        struct Primitive: Decodable {
            var attributes: [String: Int]?
            var indices: Int?
            var material: Int?
            var mode: Int?
        }
        struct Accessor: Decodable {
            struct Sparse: Decodable {
                struct Indices: Decodable {
                    var bufferView: Int
                    var byteOffset: Int?
                    var componentType: Int
                }
                struct Values: Decodable {
                    var bufferView: Int
                    var byteOffset: Int?
                }
                var count: Int
                var indices: Indices
                var values: Values
            }
            var bufferView: Int?
            var byteOffset: Int?
            var componentType: Int
            var normalized: Bool?
            var count: Int
            var type: String
            var sparse: Sparse?
        }
        struct BufferView: Decodable {
            var buffer: Int
            var byteOffset: Int?
            var byteLength: Int
            var byteStride: Int?
        }
        struct Buffer: Decodable {
            var uri: String?
            var byteLength: Int?
        }
        struct Material: Decodable {
            struct Metallic: Decodable {
                struct Info: Decodable {
                    var index: Int
                    var texCoord: Int?
                }
                var baseColorFactor: [Double]?
                var baseColorTexture: Info?
            }
            var pbrMetallicRoughness: Metallic?
        }
        struct Texture: Decodable { var source: Int? }
        struct Image: Decodable {
            var uri: String?
            var bufferView: Int?
        }
        var asset: Asset?
        var scene: Int?
        var scenes: [Scene]?
        var nodes: [Node]?
        var meshes: [Mesh]?
        var accessors: [Accessor]?
        var bufferViews: [BufferView]?
        var buffers: [Buffer]?
        var materials: [Material]?
        var textures: [Texture]?
        var images: [Image]?
        var extensionsRequired: [String]?
    }

    private static func damaged(_ what: String) -> ModelError { ModelError("This glTF file is damaged: \(what).") }

    package static func read(
        _ data: Data, siblings: SiblingFiles = SiblingFiles(of: nil), limits: ModelLimits = .standard, picture: ModelPictureDecoder? = nil
    ) throws -> Model3D {
        var json = data
        var binary: Data?
        let isBinary = data.starts(with: Array("glTF".utf8))
        if isBinary { (json, binary) = try chunks(data) }
        let document: Document
        do { document = try JSONDecoder().decode(Document.self, from: json) } catch {
            throw json.first == 0x7B || isBinary ? damaged("its JSON can't be read") : ModelError("This isn't a glTF file: it isn't JSON.")
        }
        guard document.asset?.version?.hasPrefix("2") == true else {
            throw document.asset?.version == nil
                ? ModelError("This isn't a glTF file: it doesn't say its version.") : ModelError("Only glTF 2.0 is shown; this file is glTF \(document.asset?.version?.prefix(8) ?? "1.0").")
        }
        let fine: Set<String> = [
            "KHR_mesh_quantization", "KHR_materials_unlit", "KHR_texture_transform", "KHR_lights_punctual", "KHR_materials_emissive_strength",
            "KHR_materials_clearcoat", "KHR_materials_transmission", "KHR_materials_ior", "KHR_materials_specular", "KHR_materials_sheen", "KHR_materials_volume",
        ]
        for name in document.extensionsRequired ?? [] where !fine.contains(name) {
            throw ModelError(
                name == "KHR_draco_mesh_compression" || name.contains("meshopt")
                    ? "This glTF file's shapes are compressed (\(name.prefix(60))), which isn't read here." : "This glTF file needs \(name.prefix(60)), which isn't read here.")
        }
        var reader = Reader(document: document, binary: binary, siblings: siblings, limits: limits, picture: picture)
        return try reader.model(isBinary ? .glb : .gltf)
    }

    /// A GLB's JSON and its binary part.
    private static func chunks(_ data: Data) throws -> (Data, Data?) {
        try data.withUnsafeBytes { bytes in
            var reader = ByteReader(bytes, from: 4)
            guard let version = reader.integer(UInt32.self), let length = reader.integer(UInt32.self) else { throw damaged("it ends in its header") }
            guard version == 2 else { throw ModelError("Only glTF 2.0 is shown; this file is glTF \(version).0.") }
            guard Int(length) <= bytes.count else { throw damaged("it is cut short") }
            var json: Data?
            var binary: Data?
            while let size = reader.integer(UInt32.self), let kind = reader.integer(UInt32.self) {
                guard Int(size) <= reader.remaining else { throw damaged("it is cut short") }
                let part = data[(data.startIndex + reader.offset)..<(data.startIndex + reader.offset + Int(size))]
                if kind == 0x4E4F_534A, json == nil { json = Data(part) } else if kind == 0x004E_4942, binary == nil { binary = Data(part) }
                _ = reader.skip(Int(size))
            }
            guard let json else { throw damaged("it holds no scene") }
            return (json, binary)
        }
    }

    private struct Reader {
        let document: Document
        let binary: Data?
        let siblings: SiblingFiles
        let limits: ModelLimits
        var shelf: PictureShelf
        var model = Model3D(format: .gltf, unit: .meter, up: .y)
        var buffers: [Int: Data] = [:]
        var bufferBytes = 0
        /// A mesh's primitives, once read: many nodes may hold one.
        var read: [Int: [Int]] = [:]
        var visited = 0
        var triangles = 0
        var vertices = 0

        init(document: Document, binary: Data?, siblings: SiblingFiles, limits: ModelLimits, picture: ModelPictureDecoder?) {
            self.document = document
            self.binary = binary
            self.siblings = siblings
            self.limits = limits
            shelf = PictureShelf(limits: limits, decode: picture)
        }

        mutating func model(_ format: ModelFormat) throws -> Model3D {
            model.format = format
            let nodes = document.nodes ?? []
            var roots: [Int]
            if let scenes = document.scenes, !scenes.isEmpty {
                let scene = document.scene ?? 0
                guard scenes.indices.contains(scene) else { throw damaged("its scene isn't there") }
                roots = scenes[scene].nodes ?? []
            } else {
                let children = Set(nodes.flatMap { $0.children ?? [] })
                roots = nodes.indices.filter { !children.contains($0) }
            }
            for root in roots { try visit(root, .identity, depth: 0) }
            model.textures = shelf.textures
            return try model.finished(limits)
        }

        private mutating func visit(_ index: Int, _ outer: Transform, depth: Int) throws {
            guard let nodes = document.nodes, nodes.indices.contains(index) else { throw damaged("a node isn't there") }
            visited += 1
            // A tree in the format; one that comes back to itself is not.
            guard depth <= 256, visited <= limits.instances * 4 else { throw ModelError("This glTF file nests its nodes too deep to show, or in a circle.") }
            let node = nodes[index]
            let transform = outer.after(try self.transform(node))
            if let mesh = node.mesh {
                guard let meshes = document.meshes, meshes.indices.contains(mesh) else { throw damaged("a mesh isn't there") }
                let pieces = try primitives(mesh)
                if !pieces.isEmpty {
                    let part = model.parts.count
                    guard part < limits.parts else { throw ModelError("Too many parts to show here: more than \(ModelLimits.grouped(limits.parts)).") }
                    model.parts.append(.init(name: node.name ?? meshes[mesh].name ?? ""))
                    for piece in pieces {
                        triangles += model.meshes[piece].triangleCount
                        try limits.check(triangles: triangles)
                        model.instances.append(.init(mesh: piece, part: part, transform: transform))
                    }
                }
            }
            for child in node.children ?? [] { try visit(child, transform, depth: depth + 1) }
        }

        private func transform(_ node: Document.Node) throws -> Transform {
            if let matrix = node.matrix {
                guard matrix.count == 16 else { throw damaged("a node's place can't be read") }
                return Transform(columns: matrix.map(Float.init))
            }
            let t = node.translation ?? [0, 0, 0], r = node.rotation ?? [0, 0, 0, 1], s = node.scale ?? [1, 1, 1]
            guard t.count == 3, r.count == 4, s.count == 3 else { throw damaged("a node's place can't be read") }
            let (x, y, z, w) = (r[0], r[1], r[2], r[3])
            let columns: [Double] = [
                (1 - 2 * (y * y + z * z)) * s[0], 2 * (x * y + z * w) * s[0], 2 * (x * z - y * w) * s[0], 0,
                2 * (x * y - z * w) * s[1], (1 - 2 * (x * x + z * z)) * s[1], 2 * (y * z + x * w) * s[1], 0,
                2 * (x * z + y * w) * s[2], 2 * (y * z - x * w) * s[2], (1 - 2 * (x * x + y * y)) * s[2], 0, t[0], t[1], t[2], 1,
            ]
            return Transform(columns: columns.map(Float.init))
        }

        private mutating func primitives(_ index: Int) throws -> [Int] {
            if let known = read[index] { return known }
            var out: [Int] = []
            for primitive in document.meshes?[index].primitives ?? [] {
                let mode = primitive.mode ?? 4
                guard mode >= 4, mode <= 6 else {
                    model.note("Its lines and points aren't shown.")
                    continue
                }
                guard let position = primitive.attributes?["POSITION"] else { continue }
                var mesh = Model3D.Mesh()
                mesh.positions = try numbers(position, width: 3, of: "a shape's points")
                let count = mesh.vertexCount
                vertices += count
                try limits.check(vertices: vertices)
                if let normal = primitive.attributes?["NORMAL"] { mesh.normals = try numbers(normal, width: 3, of: "a shape's normals") }
                var corners: [UInt32]
                if let indices = primitive.indices { corners = try self.indices(indices) } else { corners = (0..<UInt32(count)).map { $0 } }
                if mode == 5, corners.count >= 3 {
                    corners = (0..<(corners.count - 2)).flatMap { $0 % 2 == 0 ? [corners[$0], corners[$0 + 1], corners[$0 + 2]] : [corners[$0 + 1], corners[$0], corners[$0 + 2]] }
                } else if mode == 6, corners.count >= 3 {
                    corners = (1..<(corners.count - 1)).flatMap { [corners[0], corners[$0], corners[$0 + 1]] }
                }
                mesh.indices = Array(corners.prefix(corners.count / 3 * 3))
                try paint(&mesh, primitive)
                out.append(model.meshes.count)
                model.meshes.append(mesh)
            }
            read[index] = out
            return out
        }

        private mutating func paint(_ mesh: inout Model3D.Mesh, _ primitive: Document.Primitive) throws {
            if let index = primitive.attributes?["COLOR_0"], let accessor = document.accessors.flatMap({ $0.indices.contains(index) ? $0[index] : nil }) {
                let width = accessor.type == "VEC4" ? 4 : 3
                let values = try numbers(index, width: width, of: "a shape's colours")
                mesh.vertexColors = (0..<(values.count / width)).map {
                    ModelColor.packLinear(Double(values[$0 * width]), Double(values[$0 * width + 1]), Double(values[$0 * width + 2]))
                }
            }
            guard let index = primitive.material, let materials = document.materials, materials.indices.contains(index), let metallic = materials[index].pbrMetallicRoughness
            else { return }
            if let texture = metallic.baseColorTexture, let textures = document.textures, textures.indices.contains(texture.index),
                let source = textures[texture.index].source, let images = document.images, images.indices.contains(source),
                let uv = primitive.attributes?["TEXCOORD_\(max(texture.texCoord ?? 0, 0))"]
            {
                mesh.uvs = try numbers(uv, width: 2, of: "a shape's picture")
                let data = try image(images[source])
                mesh.texture = shelf.add("\(source)") { data }
                if mesh.texture == nil { model.note("A picture it is covered with couldn't be read.") }
            }
            if let factor = metallic.baseColorFactor, factor.count == 4 {
                let color = ModelColor.packLinear(factor[0], factor[1], factor[2], factor[3])
                // White over a picture changes nothing.
                if mesh.texture == nil || factor.prefix(3).contains(where: { $0 < 0.999 }) { mesh.color = color }
            }
        }

        private mutating func image(_ image: Document.Image) throws -> Data? {
            if let view = image.bufferView { return try self.view(view).map { Data($0) } }
            guard let uri = image.uri else { return nil }
            if uri.hasPrefix("data:") { return Self.inline(uri) }
            return try? siblings.read(uri.removingPercentEncoding ?? uri, atMost: 64 << 20)
        }

        private static func inline(_ uri: String) -> Data? {
            guard let comma = uri.firstIndex(of: ","), uri[..<comma].hasSuffix(";base64") else { return nil }
            return Data(base64Encoded: String(uri[uri.index(after: comma)...]), options: .ignoreUnknownCharacters)
        }

        // MARK: Buffers

        private mutating func buffer(_ index: Int) throws -> Data {
            if let known = buffers[index] { return known }
            guard let all = document.buffers, all.indices.contains(index) else { throw damaged("a buffer isn't there") }
            let data: Data
            if let uri = all[index].uri {
                if uri.hasPrefix("data:") {
                    guard let inline = Self.inline(uri) else { throw damaged("a buffer written inside it can't be read") }
                    data = inline
                } else {
                    let name = uri.removingPercentEncoding ?? uri
                    do { data = try siblings.read(name, atMost: limits.fileBytes - Int64(bufferBytes)) } catch .outside {
                        throw ModelError("This glTF file keeps its shapes outside its own folder, so they weren't read.")
                    } catch .tooLarge {
                        throw ModelError("This glTF file's shapes are too large to show here: more than \(ModelLimits.size(limits.fileBytes)).")
                    } catch {
                        throw ModelError("This glTF file keeps its shapes in \(name.prefix(80)), which isn't beside it.")
                    }
                }
            } else {
                guard index == 0, let binary else { throw damaged("a buffer isn't there") }
                data = binary
            }
            bufferBytes += data.count
            buffers[index] = data
            return data
        }

        private mutating func view(_ index: Int) throws -> Data? {
            guard let views = document.bufferViews, views.indices.contains(index) else { throw damaged("a part of a buffer isn't there") }
            let view = views[index]
            let data = try buffer(view.buffer)
            let start = view.byteOffset ?? 0
            guard start >= 0, view.byteLength >= 0, start <= data.count, view.byteLength <= data.count - start else { throw damaged("a buffer ends too early") }
            return data[(data.startIndex + start)..<(data.startIndex + start + view.byteLength)]
        }

        private static func size(_ componentType: Int) -> Int? {
            switch componentType {
            case 5120, 5121: 1
            case 5122, 5123: 2
            case 5125, 5126: 4
            default: nil
            }
        }

        private static func number(_ bytes: UnsafeRawBufferPointer, _ at: Int, _ type: Int, _ normalized: Bool) -> Float {
            switch type {
            case 5120:
                let value = Float(bytes.loadUnaligned(fromByteOffset: at, as: Int8.self))
                return normalized ? max(value / 127, -1) : value
            case 5121: return Float(bytes[at]) / (normalized ? 255 : 1)
            case 5122:
                let value = Float(Int16(littleEndian: bytes.loadUnaligned(fromByteOffset: at, as: Int16.self)))
                return normalized ? max(value / 32767, -1) : value
            case 5123: return Float(UInt16(littleEndian: bytes.loadUnaligned(fromByteOffset: at, as: UInt16.self))) / (normalized ? 65535 : 1)
            case 5125: return Float(UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: at, as: UInt32.self)))
            default: return Float(bitPattern: UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: at, as: UInt32.self)))
            }
        }

        /// Every value of an accessor, `width` a time; `count` only after its
        /// bytes are known to be there.
        private mutating func numbers(_ index: Int, width: Int, of what: String) throws -> [Float] {
            guard let accessors = document.accessors, accessors.indices.contains(index) else { throw damaged("\(what) aren't there") }
            let accessor = accessors[index]
            let widths = ["SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4]
            guard widths[accessor.type] == width, let size = Self.size(accessor.componentType), accessor.count >= 0 else { throw damaged("\(what) can't be read") }
            try limits.check(vertices: accessor.count)
            var out = [Float](repeating: 0, count: accessor.count * width)
            let normalized = accessor.normalized == true
            if let at = accessor.bufferView, let data = try view(at), accessor.count > 0 {
                let stride = document.bufferViews?[at].byteStride ?? width * size
                let start = accessor.byteOffset ?? 0
                guard stride > 0, stride <= 4096, start >= 0, start <= data.count, (accessor.count - 1) * stride + width * size <= data.count - start else {
                    throw damaged("a buffer ends too early")
                }
                data.withUnsafeBytes { bytes in
                    for item in 0..<accessor.count {
                        for part in 0..<width { out[item * width + part] = Self.number(bytes, start + item * stride + part * size, accessor.componentType, normalized) }
                    }
                }
            }
            if let sparse = accessor.sparse {
                guard sparse.count >= 0, sparse.count <= accessor.count, let indexSize = Self.size(sparse.indices.componentType), let places = try view(sparse.indices.bufferView),
                    let values = try view(sparse.values.bufferView)
                else { throw damaged("\(what) can't be read") }
                let placeStart = sparse.indices.byteOffset ?? 0, valueStart = sparse.values.byteOffset ?? 0
                guard placeStart >= 0, valueStart >= 0, placeStart <= places.count, valueStart <= values.count, sparse.count * indexSize <= places.count - placeStart,
                    sparse.count * width * size <= values.count - valueStart
                else { throw damaged("a buffer ends too early") }
                for item in 0..<sparse.count {
                    let place = places.withUnsafeBytes { Self.whole($0, placeStart + item * indexSize, sparse.indices.componentType) }
                    guard place < accessor.count else { throw damaged("\(what) can't be read") }
                    values.withUnsafeBytes { bytes in
                        for part in 0..<width {
                            out[place * width + part] = Self.number(bytes, valueStart + (item * width + part) * size, accessor.componentType, normalized)
                        }
                    }
                }
            }
            return out
        }

        private static func whole(_ bytes: UnsafeRawBufferPointer, _ at: Int, _ type: Int) -> Int {
            switch type {
            case 5121: Int(bytes[at])
            case 5123: Int(UInt16(littleEndian: bytes.loadUnaligned(fromByteOffset: at, as: UInt16.self)))
            case 5125: Int(UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: at, as: UInt32.self)))
            default: .max
            }
        }

        private mutating func indices(_ index: Int) throws -> [UInt32] {
            guard let accessors = document.accessors, accessors.indices.contains(index) else { throw damaged("a shape's triangles aren't there") }
            let accessor = accessors[index]
            guard accessor.type == "SCALAR", [5121, 5123, 5125].contains(accessor.componentType), let size = Self.size(accessor.componentType), accessor.count >= 0,
                let at = accessor.bufferView, let data = try view(at)
            else { throw damaged("a shape's triangles can't be read") }
            try limits.check(triangles: accessor.count / 3)
            let start = accessor.byteOffset ?? 0
            guard start >= 0, start <= data.count, accessor.count * size <= data.count - start else { throw damaged("a buffer ends too early") }
            return data.withUnsafeBytes { bytes in (0..<accessor.count).map { UInt32(truncatingIfNeeded: Self.whole(bytes, start + $0 * size, accessor.componentType)) } }
        }
    }
}
