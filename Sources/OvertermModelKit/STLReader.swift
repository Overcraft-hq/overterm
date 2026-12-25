import Foundation

/// STL, binary and ASCII. It has no units, no bodies and (but for two old
/// habits in the binary one) no colours.
package enum STLReader {
    /// Binary by its size — 84 bytes and 50 a triangle —, never by its first
    /// word: binary files beginning "solid" are common.
    package static func isBinary(_ bytes: UnsafeRawBufferPointer) -> Bool {
        guard bytes.count >= 84 else { return false }
        let count = Int(UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: 80, as: UInt32.self)))
        if bytes.count == 84 + count * 50 { return true }
        // Cut short, or with something after: a text one holds no zero byte.
        return bytes.prefix(512).contains(0)
    }

    package static func read(_ bytes: UnsafeRawBufferPointer, limits: ModelLimits = .standard) throws -> Model3D {
        if isBinary(bytes) { return try binary(bytes, limits) }
        return try ascii(bytes, limits)
    }

    private static func binary(_ bytes: UnsafeRawBufferPointer, _ limits: ModelLimits) throws -> Model3D {
        let claimed = Int(UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: 80, as: UInt32.self)))
        let count = min(claimed, (bytes.count - 84) / 50)
        try limits.check(triangles: count)
        guard count > 0 else {
            throw ModelError(claimed > 0 ? "This STL file is damaged: it ends before its first triangle." : "Nothing to show: this STL file has no triangles.")
        }
        var model = Model3D(format: .stl)
        if count < claimed { model.note("The file is cut short: \(ModelLimits.grouped(count)) of its \(ModelLimits.grouped(claimed)) triangles are here.") }
        var mesh = Model3D.Mesh()
        // Materialise Magics: "COLOR=" and four bytes in the header, and a
        // triangle's own where bit 15 is clear, red lowest. Others (VisCAM):
        // bit 15 set says a colour is there, blue lowest.
        var magics = false
        let header = bytes.prefix(80)
        if let at = (0..<(80 - 10)).first(where: { header[$0..<($0 + 6)].elementsEqual("COLOR=".utf8) }) {
            magics = true
            mesh.color = ModelColor.pack(Double(bytes[at + 6]) / 255, Double(bytes[at + 7]) / 255, Double(bytes[at + 8]) / 255)
        }
        var welder = VertexWelder(expecting: count / 2 + 3)
        mesh.indices.reserveCapacity(count * 3)
        var colors: [UInt32] = []
        for triangle in 0..<count {
            let at = 84 + triangle * 50
            for corner in 0..<3 {
                let base = at + 12 + corner * 12
                let x = Float(bitPattern: UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: base, as: UInt32.self)))
                let y = Float(bitPattern: UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: base + 4, as: UInt32.self)))
                let z = Float(bitPattern: UInt32(littleEndian: bytes.loadUnaligned(fromByteOffset: base + 8, as: UInt32.self)))
                guard abs(x) < 1e15, abs(y) < 1e15, abs(z) < 1e15 else { throw ModelError("This STL file is damaged: a point's place isn't a number.") }
                mesh.indices.append(welder.index(x, y, z))
            }
            let attribute = UInt16(littleEndian: bytes.loadUnaligned(fromByteOffset: at + 48, as: UInt16.self))
            let own = magics ? attribute & 0x8000 == 0 : attribute & 0x8000 != 0
            if own {
                if colors.isEmpty { colors = [UInt32](repeating: 0, count: count) }
                let low = Double(attribute & 31) / 31, middle = Double(attribute >> 5 & 31) / 31, high = Double(attribute >> 10 & 31) / 31
                colors[triangle] = magics ? ModelColor.pack(low, middle, high) : ModelColor.pack(high, middle, low)
            }
        }
        mesh.positions = welder.positions
        mesh.triangleColors = colors
        model.meshes = [mesh]
        model.parts = [.init(name: "")]
        model.instances = [.init(mesh: 0, part: 0)]
        return try model.finished(limits, countingShells: true)
    }

    private static func ascii(_ bytes: UnsafeRawBufferPointer, _ limits: ModelLimits) throws -> Model3D {
        var model = Model3D(format: .stl)
        var reader = ByteReader(bytes)
        var welder = VertexWelder(expecting: bytes.count / 600)
        var mesh = Model3D.Mesh()
        var name = ""
        var corners: [UInt32] = []
        var total = 0
        var sawSolid = false
        func close() {
            guard !mesh.indices.isEmpty else { return }
            mesh.positions = welder.positions
            model.instances.append(.init(mesh: model.meshes.count, part: model.parts.count))
            model.meshes.append(mesh)
            model.parts.append(.init(name: name))
            mesh = Model3D.Mesh()
            welder = VertexWelder()
        }
        while !reader.isAtEnd {
            reader.skipWhitespace()
            guard let word = reader.word() else { break }
            if word.says("vertex") {
                guard let x = reader.number().flatMap(Float.init(coordinate:)), let y = reader.number().flatMap(Float.init(coordinate:)),
                    let z = reader.number().flatMap(Float.init(coordinate:))
                else { throw ModelError("This STL file is damaged: a point's place isn't a number.") }
                corners.append(welder.index(x, y, z))
            } else if word.says("endloop") || word.says("endfacet") {
                // Three points a facet; one with more is its fan.
                if corners.count >= 3 {
                    for index in 1..<(corners.count - 1) { mesh.indices += [corners[0], corners[index], corners[index + 1]] }
                    total += corners.count - 2
                    try limits.check(triangles: total)
                }
                corners.removeAll(keepingCapacity: true)
            } else if word.says("solid") {
                close()
                let start = reader.offset
                name = reader.restOfLine()
                // The whole file on one line: the name ends where it does.
                if let facet = name.range(of: "facet", options: .caseInsensitive) {
                    name = name[..<facet.lowerBound].trimmingCharacters(in: .whitespaces)
                    reader.offset = start
                }
                sawSolid = true
                guard model.parts.count <= limits.parts else { throw ModelError("Too many parts to show here: more than \(ModelLimits.grouped(limits.parts)).") }
            } else if !sawSolid {
                throw ModelError("This isn't an STL file: it is neither the binary kind nor the text one.")
            } else if word.says("endsolid") {
                reader.skipLine()
            }
        }
        close()
        guard sawSolid else { throw ModelError("This isn't an STL file: it is neither the binary kind nor the text one.") }
        guard total > 0 else { throw ModelError("Nothing to show: this STL file has no triangles.") }
        return try model.finished(limits, countingShells: true)
    }
}
