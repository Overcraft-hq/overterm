import Foundation

/// PLY, its three encodings: points with colours and normals, faces of any
/// number of corners.
package enum PLYReader {
    private enum Scalar {
        case int8, uint8, int16, uint16, int32, uint32, float, double

        static func of(_ word: String) -> Scalar? {
            switch word {
            case "char", "int8": .int8
            case "uchar", "uint8": .uint8
            case "short", "int16": .int16
            case "ushort", "uint16": .uint16
            case "int", "int32": .int32
            case "uint", "uint32": .uint32
            case "float", "float32": .float
            case "double", "float64": .double
            default: nil
            }
        }

        /// A colour's part: whole numbers are of 255 (or 65535).
        var whole: Double {
            switch self {
            case .int8, .uint8, .int32, .uint32: 255
            case .int16, .uint16: 65535
            case .float, .double: 1
            }
        }
    }

    private struct Property {
        var name: String
        var type: Scalar
        /// A list's count.
        var count: Scalar?
    }

    private struct Element {
        var name: String
        var count: Int
        var properties: [Property] = []
    }

    private enum Encoding { case ascii, little, big }

    package static func isText(_ bytes: UnsafeRawBufferPointer) -> Bool {
        String(decoding: bytes.prefix(256), as: UTF8.self).contains("format ascii")
    }

    package static func read(_ bytes: UnsafeRawBufferPointer, limits: ModelLimits = .standard) throws -> Model3D {
        var reader = ByteReader(bytes)
        guard reader.restOfLine() == "ply" else { throw ModelError("This isn't a PLY file: it doesn't begin as one.") }
        var encoding: Encoding?
        var elements: [Element] = []
        var ended = false
        for _ in 0..<1000 {
            let line = reader.restOfLine()
            let words = line.split(separator: " ").map(String.init)
            switch words.first {
            case "format" where words.count > 1:
                encoding = words[1] == "ascii" ? .ascii : words[1] == "binary_little_endian" ? .little : words[1] == "binary_big_endian" ? .big : nil
            case "element" where words.count == 3:
                guard let count = Int(words[2]), count >= 0 else { throw damaged }
                elements.append(Element(name: words[1], count: count))
            case "property" where words.count == 5 && words[1] == "list":
                guard !elements.isEmpty, let count = Scalar.of(words[2]), let type = Scalar.of(words[3]) else { throw damaged }
                elements[elements.count - 1].properties.append(Property(name: words[4], type: type, count: count))
            case "property" where words.count == 3:
                guard !elements.isEmpty, let type = Scalar.of(words[1]) else { throw damaged }
                elements[elements.count - 1].properties.append(Property(name: words[2], type: type))
            case "end_header": ended = true
            default: break
            }
            if ended || reader.isAtEnd { break }
        }
        guard ended, let encoding else { throw damaged }
        guard let vertices = elements.first(where: { $0.name == "vertex" }) else { throw ModelError("Nothing to show: this PLY file has no points.") }
        try limits.check(vertices: vertices.count)
        guard let faces = elements.first(where: { $0.name == "face" }), faces.count > 0 else {
            throw ModelError("This PLY file is a cloud of \(ModelLimits.grouped(vertices.count)) points with no faces between them, which isn't shown.")
        }
        try limits.check(triangles: faces.count)

        func value(_ type: Scalar) throws -> Double {
            let value: Double?
            let big = encoding == .big
            if encoding == .ascii {
                reader.skipWhitespace()
                value = reader.number()
            } else {
                switch type {
                case .int8: value = reader.integer(Int8.self).map(Double.init)
                case .uint8: value = reader.integer(UInt8.self).map(Double.init)
                case .int16: value = reader.integer(Int16.self, bigEndian: big).map(Double.init)
                case .uint16: value = reader.integer(UInt16.self, bigEndian: big).map(Double.init)
                case .int32: value = reader.integer(Int32.self, bigEndian: big).map(Double.init)
                case .uint32: value = reader.integer(UInt32.self, bigEndian: big).map(Double.init)
                case .float: value = reader.float(bigEndian: big).map(Double.init)
                case .double: value = reader.double(bigEndian: big)
                }
            }
            guard let value else { throw cut }
            return value
        }

        var mesh = Model3D.Mesh()
        var total = 0
        for element in elements {
            // An element with nothing in it takes no bytes however many it claims.
            guard !element.properties.isEmpty, element.count > 0 else { continue }
            let slots: [Int?] = element.properties.map { property in
                switch property.name {
                case "x": 0
                case "y": 1
                case "z": 2
                case "nx": 3
                case "ny": 4
                case "nz": 5
                case "red", "diffuse_red", "r": 6
                case "green", "diffuse_green", "g": 7
                case "blue", "diffuse_blue", "b": 8
                case "u", "s", "texture_u": nil
                default: nil
                }
            }
            let isVertex = element.name == "vertex"
            let isFace = element.name == "face"
            if isVertex, Set(slots.compactMap { $0 }).isSuperset(of: [0, 1, 2]) == false { throw damaged }
            let hasNormals = Set(slots.compactMap { $0 }).isSuperset(of: [3, 4, 5])
            let hasColors = Set(slots.compactMap { $0 }).isSuperset(of: [6, 7, 8])
            var row = [Double](repeating: 0, count: 9)
            var corners: [Int] = []
            for _ in 0..<element.count {
                corners.removeAll(keepingCapacity: true)
                for (index, property) in element.properties.enumerated() {
                    if let count = property.count {
                        let length = try value(count)
                        guard length >= 0, length <= 100_000 else { throw damaged }
                        let isCorners = isFace && (property.name == "vertex_indices" || property.name == "vertex_index")
                        for _ in 0..<Int(length) {
                            let item = try value(property.type)
                            if isCorners { corners.append(item >= 0 && item < 4_294_967_295 ? Int(item) : -1) }
                        }
                    } else {
                        let item = try value(property.type)
                        if let slot = slots[index] { row[slot] = slot >= 6 ? item / property.type.whole : item }
                    }
                }
                if isVertex {
                    guard let x = Float(coordinate: row[0]), let y = Float(coordinate: row[1]), let z = Float(coordinate: row[2]) else { throw damaged }
                    mesh.positions += [x, y, z]
                    if hasNormals { mesh.normals += row[3..<6].map { Float($0) } }
                    if hasColors { mesh.vertexColors.append(ModelColor.pack(row[6], row[7], row[8])) }
                } else if isFace, corners.count >= 3 {
                    total += corners.count - 2
                    try limits.check(triangles: total)
                    guard corners.allSatisfy({ $0 >= 0 && $0 < vertices.count }) else { throw ModelError("This PLY file is damaged: a face names a point that isn't there.") }
                    if hasColors {
                        for _ in 0..<(corners.count - 2) { mesh.triangleColors.append(ModelColor.pack(row[6], row[7], row[8])) }
                    }
                    if corners.count == 3 {
                        mesh.indices += corners.map(UInt32.init)
                    } else if corners.allSatisfy({ $0 * 3 + 2 < mesh.positions.count }) {
                        let cut = MeshTools.triangulate(corners.map { SIMD3(mesh.positions[$0 * 3], mesh.positions[$0 * 3 + 1], mesh.positions[$0 * 3 + 2]) })
                        for (a, b, c) in cut { mesh.indices += [UInt32(corners[a]), UInt32(corners[b]), UInt32(corners[c])] }
                    } else {
                        // Faces before their points: a fan needs none.
                        for index in 1..<(corners.count - 1) { mesh.indices += [corners[0], corners[index], corners[index + 1]].map(UInt32.init) }
                    }
                }
            }
        }
        guard total > 0 else { throw ModelError("Nothing to show: this PLY file has no faces.") }
        var model = Model3D(format: .ply)
        model.meshes = [mesh]
        model.parts = [.init(name: "")]
        model.instances = [.init(mesh: 0, part: 0)]
        return try model.finished(limits, countingShells: true)
    }

    private static let damaged = ModelError("This PLY file is damaged: its header can't be read.")
    private static let cut = ModelError("This PLY file is damaged: it ends before its last face.")
}
