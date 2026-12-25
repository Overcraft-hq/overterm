import Foundation
import ModelIO
import OvertermModelKit

/// USD and USDZ through ModelIO, the system's own reader of them.
enum USDReader {
    static func read(_ url: URL, _ limits: ModelLimits) throws -> Model3D {
        let asset = MDLAsset(url: url, vertexDescriptor: nil, bufferAllocator: nil)
        // It says why only to its own log.
        guard asset.count > 0 else { throw ModelError("Nothing to show: no shapes could be read from this USD file, or they are in files outside its folder.") }
        asset.loadTextures()
        let unit = (asset.responds(to: Selector(("metersPerUnit"))) ? asset.value(forKey: "metersPerUnit") as? NSNumber : nil)?.doubleValue ?? 0.01
        var walk = Walk(limits: limits, model: Model3D(format: .usd, unit: ModelUnit.of(meters: unit), up: asset.upAxis.z > 0.5 ? .z : .y))
        for index in 0..<asset.count { try walk.visit(asset.object(at: index), .identity, name: "", depth: 0) }
        return try walk.model.finished(limits)
    }

    private struct Walk {
        let limits: ModelLimits
        var model: Model3D
        var visited = 0
        var triangles = 0
        var vertices = 0
        /// A mesh's pieces once read, and a picture's number.
        var read: [ObjectIdentifier: [Int]] = [:]
        var pictures: [ObjectIdentifier: Int?] = [:]
        var pictureBytes = 0

        mutating func visit(_ object: MDLObject, _ outer: Transform, name: String, depth: Int) throws {
            visited += 1
            guard depth < 256, visited <= limits.instances * 4 else { throw ModelError("This USD file nests its objects too deep to show, or holds too many.") }
            var transform = outer
            if let matrix = object.transform?.matrix {
                let c = matrix.columns
                transform = outer.after(Transform(columns: [c.0, c.1, c.2, c.3].flatMap { [$0.x, $0.y, $0.z, $0.w] }))
            }
            // A prototype many places share.
            if let instance = object.instance { try visit(instance, transform, name: object.name, depth: depth + 1) }
            if let mesh = object as? MDLMesh { try add(mesh, transform, name: mesh.name.isEmpty ? name : mesh.name) }
            for child in object.children.objects { try visit(child, transform, name: object.name.isEmpty ? name : object.name, depth: depth + 1) }
        }

        private mutating func add(_ source: MDLMesh, _ transform: Transform, name: String) throws {
            let pieces: [Int]
            if let known = read[ObjectIdentifier(source)] {
                pieces = known
            } else {
                pieces = try meshes(source)
                read[ObjectIdentifier(source)] = pieces
            }
            guard !pieces.isEmpty else { return }
            let part = model.parts.count
            guard part < limits.parts else { throw ModelError("Too many parts to show here: more than \(ModelLimits.grouped(limits.parts)).") }
            model.parts.append(.init(name: name))
            for piece in pieces {
                triangles += model.meshes[piece].triangleCount
                try limits.check(triangles: triangles)
                model.instances.append(.init(mesh: piece, part: part, transform: transform))
            }
        }

        private func values(_ mesh: MDLMesh, _ name: String, _ format: MDLVertexFormat, _ width: Int) -> [Float] {
            guard let data = mesh.vertexAttributeData(forAttributeNamed: name, as: format) else { return [] }
            let count = mesh.vertexCount
            guard data.stride >= 0, count > 0, (count - 1) * data.stride + width * 4 <= data.bufferSize else { return [] }
            var out = [Float](repeating: 0, count: count * width)
            for vertex in 0..<count {
                for part in 0..<width { out[vertex * width + part] = data.dataStart.loadUnaligned(fromByteOffset: vertex * data.stride + part * 4, as: Float.self) }
            }
            return out
        }

        private mutating func meshes(_ source: MDLMesh) throws -> [Int] {
            vertices += source.vertexCount
            try limits.check(vertices: vertices)
            var base = Model3D.Mesh()
            base.positions = values(source, MDLVertexAttributePosition, .float3, 3)
            base.normals = values(source, MDLVertexAttributeNormal, .float3, 3)
            base.uvs = values(source, MDLVertexAttributeTextureCoordinate, .float2, 2)
            // Its first line is the picture's bottom one.
            for index in stride(from: 1, to: base.uvs.count, by: 2) { base.uvs[index] = 1 - base.uvs[index] }
            let colors = values(source, MDLVertexAttributeColor, .float3, 3)
            var out: [Int] = []
            for case let submesh as MDLSubmesh in source.submeshes ?? [] {
                let count = submesh.indexCount
                guard submesh.geometryType == .triangles, count >= 3 else { continue }
                let buffer = submesh.indexBuffer(asIndexType: .uInt32)
                guard count * 4 <= buffer.length else { continue }
                var mesh = base
                let map = buffer.map()
                mesh.indices = (0..<(count / 3 * 3)).map { map.bytes.loadUnaligned(fromByteOffset: $0 * 4, as: UInt32.self) }
                if let material = submesh.material { paint(&mesh, material) }
                // A colour said on the mesh itself, where its material has none.
                if mesh.texture == nil, mesh.color == nil, !colors.isEmpty {
                    mesh.vertexColors = (0..<source.vertexCount).map { ModelColor.packLinear(Double(colors[$0 * 3]), Double(colors[$0 * 3 + 1]), Double(colors[$0 * 3 + 2])) }
                }
                out.append(model.meshes.count)
                model.meshes.append(mesh)
            }
            return out
        }

        private mutating func paint(_ mesh: inout Model3D.Mesh, _ material: MDLMaterial) {
            // ModelIO's own grey comes first under the same meaning; the
            // file's comes after it.
            for index in 0..<material.count {
                guard let property = material[index], property.semantic == .baseColor else { continue }
                if property.type == .texture, let texture = property.textureSamplerValue?.texture, !mesh.uvs.isEmpty {
                    if let number = picture(texture) {
                        mesh.texture = number
                        mesh.color = nil
                    } else {
                        model.note("A picture it is covered with couldn't be read.")
                    }
                } else if property.name != "baseColor", property.type == .float3 || property.type == .color {
                    let color = property.float3Value
                    mesh.color = ModelColor.packLinear(Double(color.x), Double(color.y), Double(color.z))
                }
            }
        }

        private mutating func picture(_ texture: MDLTexture) -> Int? {
            if let known = pictures[ObjectIdentifier(texture)] { return known }
            var number: Int?
            if model.textures.count < limits.textures, max(texture.dimensions.x, texture.dimensions.y) <= 16384, let image = texture.imageFromTexture()?.takeUnretainedValue() {
                var scaled = image
                let longest = max(image.width, image.height)
                if longest > limits.texturePixels, let space = CGColorSpace(name: CGColorSpace.sRGB) {
                    let width = max(image.width * limits.texturePixels / longest, 1), height = max(image.height * limits.texturePixels / longest, 1)
                    let context = CGContext(
                        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
                    context?.interpolationQuality = .medium
                    context?.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
                    if let made = context?.makeImage() { scaled = made }
                }
                if let pixels = Pictures.pixels(scaled), pictureBytes + pixels.rgba.count <= limits.textureBytes {
                    pictureBytes += pixels.rgba.count
                    number = model.textures.count
                    model.textures.append(pixels)
                }
            }
            pictures[ObjectIdentifier(texture)] = number
            return number
        }
    }
}
