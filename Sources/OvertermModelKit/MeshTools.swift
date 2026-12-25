import Foundation

/// Points at the same place made one: an STL writes each triangle's three on
/// their own, so a million triangles are three million points where half a
/// million would do — and only shared ones say which triangles touch.
struct VertexWelder {
    private(set) var positions: [Float] = []
    /// Open addressing: a vertex's number + 1, or 0.
    private var table: [UInt32]
    private var mask: Int

    init(expecting vertices: Int = 1024) {
        var size = 1024
        while size < vertices * 2, size < 1 << 26 { size <<= 1 }
        table = [UInt32](repeating: 0, count: size)
        mask = size - 1
        positions.reserveCapacity(vertices * 3)
    }

    var count: Int { positions.count / 3 }

    mutating func index(_ x: Float, _ y: Float, _ z: Float) -> UInt32 {
        // -0 and 0 are one place.
        let (x, y, z) = (x + 0, y + 0, z + 0)
        var slot = Self.hash(x, y, z) & mask
        while true {
            let found = table[slot]
            if found == 0 { break }
            let at = Int(found - 1) * 3
            if positions[at] == x, positions[at + 1] == y, positions[at + 2] == z { return found - 1 }
            slot = (slot + 1) & mask
        }
        let new = UInt32(count)
        positions.append(x)
        positions.append(y)
        positions.append(z)
        table[slot] = new + 1
        if count * 3 > table.count * 2 { grow() }
        return new
    }

    private mutating func grow() {
        table = [UInt32](repeating: 0, count: table.count * 2)
        mask = table.count - 1
        for vertex in 0..<count {
            var slot = Self.hash(positions[vertex * 3], positions[vertex * 3 + 1], positions[vertex * 3 + 2]) & mask
            while table[slot] != 0 { slot = (slot + 1) & mask }
            table[slot] = UInt32(vertex) + 1
        }
    }

    private static func hash(_ x: Float, _ y: Float, _ z: Float) -> Int {
        var h = UInt64(x.bitPattern) &* 0x9E37_79B9_7F4A_7C15
        h = (h ^ h >> 32 ^ UInt64(y.bitPattern)) &* 0xC2B2_AE3D_27D4_EB4F
        h = (h ^ h >> 29 ^ UInt64(z.bitPattern)) &* 0x1656_67B1_9E37_79F9
        return Int(truncatingIfNeeded: (h ^ h >> 32) & 0x7FFF_FFFF_FFFF_FFFF)
    }
}

package enum MeshTools {
    /// Two faces meeting at more than this are an edge: a cylinder's facets
    /// aren't, a chamfer is.
    static let crease: Float = 25
    /// Past this many triangles a mesh has no outline worked out.
    static let edgeTriangles = 4_000_000

    /// For each vertex, the first one at its place. nil where all differ
    /// already (`indices` can be used as they are).
    static func welded(_ mesh: Model3D.Mesh) -> [UInt32]? {
        var welder = VertexWelder(expecting: mesh.vertexCount)
        var map = [UInt32](repeating: 0, count: mesh.vertexCount)
        for vertex in 0..<mesh.vertexCount {
            map[vertex] = welder.index(mesh.positions[vertex * 3], mesh.positions[vertex * 3 + 1], mesh.positions[vertex * 3 + 2])
        }
        guard welder.count < mesh.vertexCount else { return nil }
        // Back to a vertex of the mesh's own.
        var first = [UInt32](repeating: .max, count: welder.count)
        for vertex in 0..<mesh.vertexCount where first[Int(map[vertex])] == .max { first[Int(map[vertex])] = UInt32(vertex) }
        for vertex in 0..<mesh.vertexCount { map[vertex] = first[Int(map[vertex])] }
        return map
    }

    /// The lines a drawing of it has: where two faces meet at an angle, and
    /// where a face has no neighbour, or more than one.
    static func edges(_ mesh: Model3D.Mesh, welded map: [UInt32]?) -> [UInt32] {
        let triangles = mesh.triangleCount
        guard triangles > 0, triangles <= edgeTriangles else { return [] }
        let normals = faceNormals(mesh)
        var size = 1024
        while size < triangles * 3 { size <<= 1 }
        let mask = size - 1
        // The two vertices, the triangle seen first, and what is known:
        // 1 one face, 2 two in one plane, 3 an edge.
        var keys = [UInt64](repeating: 0, count: size)
        var owner = [UInt32](repeating: 0, count: size)
        var state = [UInt8](repeating: 0, count: size)
        let limit = cos(crease * .pi / 180)
        for triangle in 0..<triangles {
            let normal = normals[triangle]
            // A sliver has no plane of its own: it says nothing of an angle.
            for side in 0..<3 {
                var a = mesh.indices[triangle * 3 + side]
                var b = mesh.indices[triangle * 3 + (side + 1) % 3]
                if let map {
                    a = map[Int(a)]
                    b = map[Int(b)]
                }
                guard a != b else { continue }
                let key = UInt64(min(a, b)) << 32 | UInt64(max(a, b))
                var slot = Int(truncatingIfNeeded: (key &* 0x9E37_79B9_7F4A_7C15) >> 20) & mask
                while state[slot] != 0, keys[slot] != key { slot = (slot + 1) & mask }
                switch state[slot] {
                case 0:
                    keys[slot] = key
                    owner[slot] = UInt32(triangle)
                    state[slot] = 1
                case 1:
                    let other = normals[Int(owner[slot])]
                    let flat = normal == .zero || other == .zero || (normal * other).sum() >= limit
                    state[slot] = flat ? 2 : 3
                default:
                    state[slot] = 3
                }
            }
        }
        var lines: [UInt32] = []
        for slot in 0..<size where state[slot] == 1 || state[slot] == 3 {
            lines.append(UInt32(keys[slot] >> 32))
            lines.append(UInt32(truncatingIfNeeded: keys[slot]))
        }
        return lines
    }

    static func faceNormals(_ mesh: Model3D.Mesh) -> [SIMD3<Float>] {
        func point(_ index: UInt32) -> SIMD3<Float> {
            let at = Int(index) * 3
            return SIMD3(mesh.positions[at], mesh.positions[at + 1], mesh.positions[at + 2])
        }
        return (0..<mesh.triangleCount).map { triangle in
            let a = point(mesh.indices[triangle * 3])
            let u = point(mesh.indices[triangle * 3 + 1]) - a
            let v = point(mesh.indices[triangle * 3 + 2]) - a
            let cross = SIMD3(u.y * v.z - u.z * v.y, u.z * v.x - u.x * v.z, u.x * v.y - u.y * v.x)
            let length = (cross * cross).sum().squareRoot()
            return length > 0 && length.isFinite ? cross / length : .zero
        }
    }

    /// How many surfaces that don't touch one another it is made of.
    static func shells(_ mesh: Model3D.Mesh, welded map: [UInt32]?) -> Int {
        var parent = (0..<UInt32(mesh.vertexCount)).map { $0 }
        func root(_ vertex: UInt32) -> UInt32 {
            var vertex = vertex
            while parent[Int(vertex)] != vertex {
                parent[Int(vertex)] = parent[Int(parent[Int(vertex)])]
                vertex = parent[Int(vertex)]
            }
            return vertex
        }
        func place(_ corner: Int) -> UInt32 { map.map { $0[Int(mesh.indices[corner])] } ?? mesh.indices[corner] }
        for triangle in 0..<mesh.triangleCount {
            let a = root(place(triangle * 3))
            let b = root(place(triangle * 3 + 1))
            parent[Int(b)] = a
            let c = root(place(triangle * 3 + 2))
            parent[Int(c)] = a
        }
        var seen = Set<UInt32>()
        for triangle in 0..<mesh.triangleCount { seen.insert(root(place(triangle * 3))) }
        return seen.count
    }

    /// A polygon's corners as triangles, for one with more than four: cut
    /// where it doesn't fold over itself, so an L-shaped face stays an L. A
    /// plain fan where that finds nothing (a polygon crossing itself).
    static func triangulate(_ corners: [SIMD3<Float>]) -> [(Int, Int, Int)] {
        let count = corners.count
        guard count >= 3 else { return [] }
        let fan = (1..<(count - 1)).map { (0, $0, $0 + 1) }
        // Past this a polygon is a disc's rim, which a fan does well.
        guard count > 3, count <= 256 else { return fan }
        var normal = SIMD3<Float>.zero
        for index in 0..<count {
            let a = corners[index], b = corners[(index + 1) % count]
            normal += SIMD3((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y))
        }
        // Seen along its normal's largest part.
        let size = SIMD3(abs(normal.x), abs(normal.y), abs(normal.z))
        let flat: [SIMD2<Float>]
        let turn: Float
        if size.x >= size.y, size.x >= size.z {
            flat = corners.map { SIMD2($0.y, $0.z) }
            turn = normal.x
        } else if size.y >= size.z {
            flat = corners.map { SIMD2($0.z, $0.x) }
            turn = normal.y
        } else {
            flat = corners.map { SIMD2($0.x, $0.y) }
            turn = normal.z
        }
        guard turn != 0, turn.isFinite else { return fan }
        func cross(_ a: Int, _ b: Int, _ c: Int) -> Float {
            let u = flat[b] - flat[a], v = flat[c] - flat[a]
            return (u.x * v.y - u.y * v.x) * (turn > 0 ? 1 : -1)
        }
        var left = Array(0..<count)
        var out: [(Int, Int, Int)] = []
        while left.count > 3 {
            let ear = left.indices.first { at in
                let a = left[(at + left.count - 1) % left.count], b = left[at], c = left[(at + 1) % left.count]
                guard cross(a, b, c) > 0 else { return false }
                return !left.contains { $0 != a && $0 != b && $0 != c && cross(a, b, $0) >= 0 && cross(b, c, $0) >= 0 && cross(c, a, $0) >= 0 }
            }
            guard let ear else { return fan }
            out.append((left[(ear + left.count - 1) % left.count], left[ear], left[(ear + 1) % left.count]))
            left.remove(at: ear)
        }
        out.append((left[0], left[1], left[2]))
        return out
    }
}

extension Model3D {
    /// The last step of every reader: what it made checked — an index past
    /// its points, a point that is no number —, what draws nothing dropped,
    /// and what the preview says and draws worked out.
    package func finished(_ limits: ModelLimits = .standard, countingShells: Bool = false) throws -> Model3D {
        var model = self
        guard instances.count <= limits.instances else { throw ModelError("Too many bodies to show here: more than \(ModelLimits.grouped(limits.instances)).") }
        try limits.check(vertices: meshes.reduce(0) { $0 + $1.vertexCount })
        for (index, mesh) in meshes.enumerated() {
            let vertices = UInt32(mesh.vertexCount)
            guard mesh.indices.count % 3 == 0, mesh.positions.count % 3 == 0, mesh.indices.allSatisfy({ $0 < vertices }) else {
                throw ModelError("This \(format.name) file is damaged: a triangle names a point that isn't there.")
            }
            guard mesh.positions.allSatisfy(\.isFinite) else { throw ModelError("This \(format.name) file is damaged: a point's place isn't a number.") }
            if mesh.normals.count != mesh.positions.count || !mesh.normals.allSatisfy(\.isFinite) { model.meshes[index].normals = [] }
            if mesh.uvs.count != mesh.vertexCount * 2 || !mesh.uvs.allSatisfy(\.isFinite) { model.meshes[index].uvs = [] }
            if mesh.vertexColors.count != mesh.vertexCount { model.meshes[index].vertexColors = [] }
            if mesh.triangleColors.count != mesh.triangleCount { model.meshes[index].triangleColors = [] }
            if let texture = mesh.texture, !textures.indices.contains(texture) || model.meshes[index].uvs.isEmpty { model.meshes[index].texture = nil }
        }
        model.instances = instances.filter { meshes.indices.contains($0.mesh) && parts.indices.contains($0.part) && meshes[$0.mesh].triangleCount > 0 && $0.transform.isFinite }
        try limits.check(triangles: model.triangleCount)
        guard !model.instances.isEmpty else { throw ModelError("Nothing to show: this \(format.name) file has no surfaces.") }
        // Parts nothing stands for gone, the rest numbered again.
        let used = Set(model.instances.map(\.part))
        guard used.count <= limits.parts else { throw ModelError("Too many parts to show here: more than \(ModelLimits.grouped(limits.parts)).") }
        var renumbered: [Int: Int] = [:]
        var kept: [Part] = []
        for (index, part) in parts.enumerated() where used.contains(index) {
            renumbered[index] = kept.count
            kept.append(Part(name: String(part.name.prefix(200))))
        }
        for index in model.instances.indices { model.instances[index].part = renumbered[model.instances[index].part] ?? 0 }
        let drawn = Set(model.instances.map(\.mesh))
        var shells = 0
        for index in model.meshes.indices {
            guard drawn.contains(index) else {
                model.meshes[index] = Mesh()
                continue
            }
            let mesh = model.meshes[index]
            let map = MeshTools.welded(mesh)
            model.meshes[index].edges = MeshTools.edges(mesh, welded: map)
            if countingShells { shells += MeshTools.shells(mesh, welded: map) }
        }
        if countingShells { model.shells = shells }
        for instance in model.instances {
            let mesh = model.meshes[instance.mesh]
            var low = SIMD3<Float>(repeating: .infinity)
            var high = SIMD3<Float>(repeating: -.infinity)
            let m = instance.transform.columns
            let (x, y, z, w) = (SIMD3(m[0], m[1], m[2]), SIMD3(m[4], m[5], m[6]), SIMD3(m[8], m[9], m[10]), SIMD3(m[12], m[13], m[14]))
            for corner in mesh.indices {
                let at = Int(corner) * 3
                let point = x * mesh.positions[at] + y * mesh.positions[at + 1] + z * mesh.positions[at + 2] + w
                low = pointwiseMin(low, point)
                high = pointwiseMax(high, point)
            }
            let size = high - low
            guard size.x.isFinite, size.y.isFinite, size.z.isFinite else { throw ModelError("This \(format.name) file is damaged: a body stands too far away to draw.") }
            let bounds = Bounds(min: low, max: high)
            kept[instance.part].bounds = kept[instance.part].bounds?.union(bounds) ?? bounds
            kept[instance.part].triangles += mesh.triangleCount
        }
        model.parts = kept
        return model
    }
}
