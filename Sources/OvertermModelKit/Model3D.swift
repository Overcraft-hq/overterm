import Foundation

/// A 3D file as the editor's preview draws it, whatever it was written as:
/// triangles, where they stand, what they are called and their colours. Made
/// by the readers in this module (and the helper's CAD and USD ones), carried
/// to the app by `ModelWire`. Foundation only: the helper process, the app
/// and the tests share it.
package struct Model3D: Sendable, Equatable {
    package enum UpAxis: String, Codable, Sendable { case y, z }

    /// One body of triangles, in its own coordinates.
    package struct Mesh: Sendable, Equatable {
        /// x, y, z of each vertex.
        package var positions: [Float] = []
        /// Three vertices a triangle.
        package var indices: [UInt32] = []
        /// x, y, z of each vertex's normal, or none: drawn flat then, each
        /// triangle by its own plane.
        package var normals: [Float] = []
        /// u, v of each vertex, or none.
        package var uvs: [Float] = []
        /// RGBA of each vertex, or none (`ModelColor`).
        package var vertexColors: [UInt32] = []
        /// RGBA of each triangle, or none; 0 where it has the mesh's.
        package var triangleColors: [UInt32] = []
        /// The whole mesh's, unless the file says none.
        package var color: UInt32?
        /// The picture laid over it, in `textures`.
        package var texture: Int?
        /// Its outline: two vertices a line, where two faces meet at an
        /// angle or one has no neighbour (`MeshTools.edges`).
        package var edges: [UInt32] = []

        package init() {}

        package init(positions: [Float], indices: [UInt32], color: UInt32? = nil) {
            self.positions = positions
            self.indices = indices
            self.color = color
        }

        package var vertexCount: Int { positions.count / 3 }
        package var triangleCount: Int { indices.count / 3 }
    }

    /// A mesh put somewhere: the same one may stand in many places.
    package struct Instance: Sendable, Equatable {
        package var mesh: Int
        package var part: Int
        /// Column-major, as Metal reads it.
        package var transform: Transform
        /// Instead of the mesh's own colour.
        package var color: UInt32?

        package init(mesh: Int, part: Int, transform: Transform = .identity, color: UInt32? = nil) {
            self.mesh = mesh
            self.part = part
            self.transform = transform
            self.color = color
        }
    }

    /// What the parts list names and hides: a body of the file.
    package struct Part: Sendable, Equatable, Codable {
        package var name: String
        /// Where it stands, all its instances together; nil when it draws nothing.
        package var bounds: Bounds?
        package var triangles = 0

        package init(name: String) { self.name = name }
    }

    package struct Texture: Sendable, Equatable {
        package var width: Int
        package var height: Int
        package var rgba: Data

        package init(width: Int, height: Int, rgba: Data) {
            self.width = width
            self.height = height
            self.rgba = rgba
        }
    }

    package struct Bounds: Sendable, Equatable, Codable {
        package var min: SIMD3<Float>
        package var max: SIMD3<Float>

        package init(min: SIMD3<Float>, max: SIMD3<Float>) {
            self.min = min
            self.max = max
        }

        package var size: SIMD3<Float> { max - min }
        package var center: SIMD3<Float> { min + (max - min) / 2 }

        package func union(_ other: Bounds) -> Bounds {
            Bounds(min: pointwiseMin(min, other.min), max: pointwiseMax(max, other.max))
        }
    }

    package var format: ModelFormat
    /// What one unit of the file is, said by the file; nil where the format
    /// has none (STL, PLY, OBJ).
    package var unit: ModelUnit?
    package var up: UpAxis
    package var parts: [Part] = []
    package var meshes: [Mesh] = []
    package var instances: [Instance] = []
    package var textures: [Texture] = []
    /// Separate closed or open surfaces, where the format has no bodies of
    /// its own (an STL is one heap of triangles); nil where `parts` are them.
    package var shells: Int?
    /// What was left out, each a sentence.
    package var notes: [String] = []

    package init(format: ModelFormat, unit: ModelUnit? = nil, up: UpAxis = .z) {
        self.format = format
        self.unit = unit
        self.up = up
    }

    /// Drawn: a mesh standing in three places counts three times.
    package var triangleCount: Int {
        instances.reduce(0) { $0 + meshes[$1.mesh].triangleCount }
    }

    package var bounds: Bounds? {
        parts.compactMap(\.bounds).reduce(nil as Bounds?) { $0?.union($1) ?? $1 }
    }

    package mutating func note(_ sentence: String) {
        if !notes.contains(sentence), notes.count < 20 { notes.append(sentence) }
    }
}

/// A 4×4 transform, column-major, in single precision.
package struct Transform: Sendable, Equatable {
    package var columns: [Float]

    package static let identity = Transform(columns: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])

    package init(columns: [Float]) {
        precondition(columns.count == 16)
        self.columns = columns
    }

    /// `self` after `inner`: a component's own transform inside its object's.
    package func after(_ inner: Transform) -> Transform {
        var out = [Float](repeating: 0, count: 16)
        for column in 0..<4 {
            for row in 0..<4 {
                var sum: Float = 0
                for k in 0..<4 { sum += columns[k * 4 + row] * inner.columns[column * 4 + k] }
                out[column * 4 + row] = sum
            }
        }
        return Transform(columns: out)
    }

    package func apply(_ x: Float, _ y: Float, _ z: Float) -> SIMD3<Float> {
        SIMD3(
            columns[0] * x + columns[4] * y + columns[8] * z + columns[12],
            columns[1] * x + columns[5] * y + columns[9] * z + columns[13],
            columns[2] * x + columns[6] * y + columns[10] * z + columns[14])
    }

    package var isFinite: Bool { columns.allSatisfy(\.isFinite) }
}

/// A file's unit of length.
package enum ModelUnit: String, Codable, Sendable, CaseIterable {
    case micron, millimeter, centimeter, meter, kilometer, inch, foot

    package var symbol: String {
        switch self {
        case .micron: "µm"
        case .millimeter: "mm"
        case .centimeter: "cm"
        case .meter: "m"
        case .kilometer: "km"
        case .inch: "in"
        case .foot: "ft"
        }
    }

    /// The unit that is `meters` long, if one of these is.
    package static func of(meters: Double) -> ModelUnit? {
        let known: [(ModelUnit, Double)] = [
            (.micron, 1e-6), (.millimeter, 1e-3), (.centimeter, 1e-2), (.meter, 1), (.kilometer, 1e3), (.inch, 0.0254), (.foot, 0.3048),
        ]
        return known.first { abs($0.1 - meters) <= $0.1 * 1e-4 }?.0
    }
}

/// The formats the preview reads, by a file's extension.
package enum ModelFormat: String, Codable, Sendable, CaseIterable {
    case stl, threeMF, step, iges, brep, obj, ply, gltf, glb, usd

    package static func of(extension ext: String) -> ModelFormat? {
        switch ext.lowercased() {
        case "stl": .stl
        case "3mf": .threeMF
        case "step", "stp": .step
        case "iges", "igs": .iges
        case "brep", "brp": .brep
        case "obj": .obj
        case "ply": .ply
        case "gltf": .gltf
        case "glb": .glb
        case "usd", "usda", "usdc", "usdz": .usd
        default: nil
        }
    }

    /// As a sentence names it.
    package var name: String {
        switch self {
        case .stl: "STL"
        case .threeMF: "3MF"
        case .step: "STEP"
        case .iges: "IGES"
        case .brep: "BREP"
        case .obj: "OBJ"
        case .ply: "PLY"
        case .gltf, .glb: "glTF"
        case .usd: "USD"
        }
    }

    /// Whether a file of `ext` may be text: the editor then tries, and its
    /// bytes decide (an STL, a PLY and a `.usd` are either).
    package static func mayBeText(extension ext: String) -> Bool {
        switch ext.lowercased() {
        case "3mf", "glb", "usdz", "usdc": false
        default: true
        }
    }

    /// Read by OpenCASCADE: exact surfaces, made triangles.
    package var isCAD: Bool { self == .step || self == .iges || self == .brep }

    /// Reads files beside its own: an OBJ's materials, a glTF's buffers, a
    /// USD's layers and pictures.
    package var hasSiblings: Bool { self == .obj || self == .gltf || self == .usd }
}

/// A colour as four bytes, red first in memory; 0 (clear black) means none.
package enum ModelColor {
    package static func pack(_ red: Double, _ green: Double, _ blue: Double, _ alpha: Double = 1) -> UInt32 {
        func byte(_ value: Double) -> UInt32 { value.isFinite ? UInt32(min(max(value, 0), 1) * 255 + 0.5) : 0 }
        // Never 0, which says "no colour": a clear one is still a colour.
        return byte(red) | byte(green) << 8 | byte(blue) << 16 | max(byte(alpha), 1) << 24
    }

    /// glTF, USD and OpenCASCADE say colours in linear light.
    package static func packLinear(_ red: Double, _ green: Double, _ blue: Double, _ alpha: Double = 1) -> UInt32 {
        func encode(_ value: Double) -> Double {
            let value = min(max(value.isFinite ? value : 0, 0), 1)
            return value <= 0.0031308 ? value * 12.92 : 1.055 * pow(value, 1 / 2.4) - 0.055
        }
        return pack(encode(red), encode(green), encode(blue), alpha)
    }

    /// `#RRGGBB` or `#RRGGBBAA`, as 3MF and slicers write them.
    package static func hex(_ text: some StringProtocol) -> UInt32? {
        let digits = text.trimmingCharacters(in: .whitespaces).drop { $0 == "#" }
        guard digits.count == 6 || digits.count == 8, let value = UInt32(digits, radix: 16) else { return nil }
        let rgba = digits.count == 6 ? value << 8 | 0xFF : value
        return rgba >> 24 | (rgba >> 16 & 0xFF) << 8 | (rgba >> 8 & 0xFF) << 16 | max(rgba & 0xFF, 1) << 24
    }
}

/// What stops a file being read, as the sentence the preview shows.
package struct ModelError: Error, Equatable {
    package let sentence: String
    package init(_ sentence: String) { self.sentence = sentence }
}

/// How much is read at all. A file past one of these is said, never half read
/// into memory: these come from anywhere.
package struct ModelLimits: Sendable {
    package var fileBytes: Int64 = 512 << 20
    /// STEP, IGES and BREP: OpenCASCADE needs many times the file's size.
    package var cadBytes: Int64 = 64 << 20
    /// Everything taken out of one 3MF, whatever its zip claims.
    package var unzippedBytes = 1 << 30
    package var zipEntries = 10_000
    package var xmlDepth = 64
    /// Drawn: a mesh used ten times counts ten times.
    package var triangles = 10_000_000
    package var vertices = 20_000_000
    package var instances = 20_000
    package var parts = 5_000
    package var textures = 64
    /// A picture's longer side, scaled down to it.
    package var texturePixels = 2048
    package var textureBytes = 256 << 20

    package init() {}
    package static let standard = ModelLimits()

    package func check(triangles count: Int) throws {
        if count > triangles { throw ModelError("Too many triangles to show here: more than \(Self.grouped(triangles)).") }
    }

    package func check(vertices count: Int) throws {
        if count > vertices { throw ModelError("Too many points to show here: more than \(Self.grouped(vertices)).") }
    }

    package static func size(_ bytes: Int64) -> String { ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) }

    /// 1000000 as "1,000,000", in whatever language the Mac is.
    package static func grouped(_ number: Int) -> String {
        var digits = Array(String(abs(number)))
        var index = digits.count - 3
        while index > 0 {
            digits.insert(",", at: index)
            index -= 3
        }
        return (number < 0 ? "-" : "") + String(digits)
    }
}
