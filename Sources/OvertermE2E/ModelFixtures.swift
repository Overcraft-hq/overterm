#if E2E
import CoreGraphics
import Foundation
import ImageIO

/// 3D files the tests and the `model3D` scenario make for themselves, one of
/// every format the preview reads: small boxes whose sizes, colours and
/// places are known. Nothing downloaded, nothing checked in.
package enum ModelFixtures {
    // MARK: Shapes

    /// A box from `at`, its triangles' outsides outwards: 8 points, 12 triangles.
    package static func box(_ size: SIMD3<Float>, at: SIMD3<Float> = .zero) -> (points: [SIMD3<Float>], triangles: [SIMD3<UInt32>]) {
        let points = (0..<8).map { corner in
            at + SIMD3(corner & 1 == 0 ? 0 : size.x, corner & 2 == 0 ? 0 : size.y, corner & 4 == 0 ? 0 : size.z)
        }
        let triangles: [SIMD3<UInt32>] = [
            [0, 2, 3], [0, 3, 1], [4, 5, 7], [4, 7, 6], [0, 1, 5], [0, 5, 4], [2, 6, 7], [2, 7, 3], [0, 4, 6], [0, 6, 2], [1, 3, 7], [1, 7, 5],
        ]
        return (points, triangles)
    }

    static func triangles(_ boxes: [(size: SIMD3<Float>, at: SIMD3<Float>)]) -> [[SIMD3<Float>]] {
        boxes.flatMap { box in
            let shape = Self.box(box.size, at: box.at)
            return shape.triangles.map { t in [shape.points[Int(t.x)], shape.points[Int(t.y)], shape.points[Int(t.z)]] }
        }
    }

    // MARK: STL

    package static func binarySTL(_ triangles: [[SIMD3<Float>]]) -> Data {
        var data = Data(count: 80)
        data.put(UInt32(triangles.count))
        for triangle in triangles {
            data.append(Data(count: 12))
            for point in triangle { data.put(point) }
            data.append(Data(count: 2))
        }
        return data
    }

    /// Two boxes apart: 24 triangles, two bodies, 60 × 20 × 30.
    package static var binarySTL: Data { binarySTL(triangles([([20, 20, 30], [0, 0, 0]), ([20, 20, 10], [40, 0, 0])])) }

    package static func asciiSTL(_ triangles: [[SIMD3<Float>]] = triangles([([40, 25, 10], [0, 0, 0])]), name: String = "bracket") -> Data {
        var text = "solid \(name)\n"
        for triangle in triangles {
            text += "  facet normal 0 0 0\n    outer loop\n"
            for point in triangle { text += "      vertex \(point.x) \(point.y) \(point.z)\n" }
            text += "    endloop\n  endfacet\n"
        }
        return Data((text + "endsolid \(name)\n").utf8)
    }

    /// A torus of `triangles` of them, about: a scan's worth, for timing.
    package static func largeSTL(triangles: Int) -> Data {
        let around = Int((Double(triangles) / 2 * 2.5).squareRoot()), tube = max(triangles / 2 / around, 3)
        let point = { (i: Int, j: Int) -> SIMD3<Float> in
            let a = Float(i % around) / Float(around) * 2 * .pi, b = Float(j % tube) / Float(tube) * 2 * .pi
            let bump = 1 + 0.12 * sin(a * 12) * cos(b * 5)
            let radius = 60 + 22 * bump * cos(b)
            return SIMD3(radius * cos(a), radius * sin(a), 22 * bump * sin(b))
        }
        let count = around * tube * 2
        var data = Data(capacity: 84 + count * 50)
        data.append(Data(count: 80))
        data.put(UInt32(count))
        var record = [UInt8](repeating: 0, count: 50)
        for i in 0..<around {
            for j in 0..<tube {
                let corners = [point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)]
                for triangle in [[0, 1, 2], [0, 2, 3]] {
                    record.withUnsafeMutableBytes { bytes in
                        for (slot, corner) in triangle.enumerated() {
                            let p = corners[corner]
                            bytes.storeBytes(of: p.x, toByteOffset: 12 + slot * 12, as: Float.self)
                            bytes.storeBytes(of: p.y, toByteOffset: 16 + slot * 12, as: Float.self)
                            bytes.storeBytes(of: p.z, toByteOffset: 20 + slot * 12, as: Float.self)
                        }
                    }
                    data.append(contentsOf: record)
                }
            }
        }
        return data
    }

    // MARK: OBJ and PLY

    /// Two groups: a red one, and one with the picture `checks.png`. Y up.
    package static var obj: String {
        let left = box([10, 10, 10]), right = box([10, 20, 10], at: [15, 0, 0])
        var text = "# made by the tests\nmtllib paint.mtl\n"
        for point in left.points + right.points { text += "v \(point.x) \(point.y) \(point.z)\n" }
        text += "vt 0 0\nvt 1 0\nvt 1 1\ng Base\nusemtl red\n"
        for t in left.triangles { text += "f \(t.x + 1) \(t.y + 1) \(t.z + 1)\n" }
        text += "g Tower\nusemtl checks\n"
        for t in right.triangles { text += "f \(t.x + 9)/1 \(t.y + 9)/2 \(t.z + 9)/3\n" }
        return text
    }

    package static let mtl = "newmtl red\nKd 0.8 0.1 0.1\nnewmtl checks\nKd 1 1 1\nmap_Kd checks.png\n"

    /// A 32 × 32 picture of blue and white squares, eight across.
    package static var checks: Data {
        let side = 32
        var pixels = [UInt8](repeating: 255, count: side * side * 4)
        for y in 0..<side {
            for x in 0..<side where (x / 4 + y / 4) % 2 == 0 {
                pixels.replaceSubrange(((y * side + x) * 4)..<((y * side + x) * 4 + 3), with: [30, 90, 200])
            }
        }
        let out = NSMutableData()
        guard let space = CGColorSpace(name: CGColorSpace.sRGB), let provider = CGDataProvider(data: Data(pixels) as CFData),
            let image = CGImage(
                width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: side * 4, space: space,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: provider, decode: nil, shouldInterpolate: false,
                intent: .defaultIntent), let writer = CGImageDestinationCreateWithData(out, "public.png" as CFString, 1, nil)
        else { return Data() }
        CGImageDestinationAddImage(writer, image, nil)
        CGImageDestinationFinalize(writer)
        return out as Data
    }

    package static func ply(binary: Bool) -> Data {
        let shape = box([30, 30, 30])
        var data = Data(
            """
            ply
            format \(binary ? "binary_little_endian" : "ascii") 1.0
            comment made by the tests
            element vertex 8
            property float x
            property float y
            property float z
            property uchar red
            property uchar green
            property uchar blue
            element face 12
            property list uchar int vertex_indices
            end_header

            """.utf8)
        let colors = shape.points.map { SIMD3<UInt8>(UInt8($0.x * 8), UInt8($0.y * 8), UInt8($0.z * 8)) }
        for (point, color) in Swift.zip(shape.points, colors) {
            if binary {
                data.put(point)
                data.append(contentsOf: [color.x, color.y, color.z])
            } else {
                data.append(Data("\(point.x) \(point.y) \(point.z) \(color.x) \(color.y) \(color.z)\n".utf8))
            }
        }
        for t in shape.triangles {
            if binary {
                data.append(3)
                for index in [t.x, t.y, t.z] { data.put(index) }
            } else {
                data.append(Data("3 \(t.x) \(t.y) \(t.z)\n".utf8))
            }
        }
        return data
    }

    // MARK: 3MF

    static func meshXML(_ size: SIMD3<Float>, attributes: (Int) -> String = { _ in "" }) -> String {
        let shape = box(size)
        let vertices = shape.points.map { "<vertex x=\"\($0.x)\" y=\"\($0.y)\" z=\"\($0.z)\"/>" }.joined()
        let triangles = shape.triangles.enumerated().map { "<triangle v1=\"\($1.x)\" v2=\"\($1.y)\" v3=\"\($1.z)\"\(attributes($0))/>" }.joined()
        return "<mesh><vertices>\(vertices)</vertices><triangles>\(triangles)</triangles></mesh>"
    }

    static let modelOpen =
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:m=\"http://schemas.microsoft.com/3dmanufacturing/material/2015/02\" xmlns:p=\"http://schemas.microsoft.com/3dmanufacturing/production/2015/06\">"
    static let rels =
        "<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>"

    package static func threeMF(model: String, others: [(String, String)] = [], stored: Bool = false) -> Data {
        zip([("_rels/.rels", Data(rels.utf8)), ("3D/3dmodel.model", Data(model.utf8))] + others.map { ($0.0, Data($0.1.utf8)) }, stored: stored)
    }

    /// A base with a green top (a colour group), and an assembly of two red
    /// pegs (base materials) stood on it: three triangles' worth of the core
    /// specification's ways to say a colour and a place.
    package static var threeMF: Data {
        threeMF(
            model: """
                \(modelOpen)<resources>
                <basematerials id="1"><base name="Red" displaycolor="#D02020FF"/><base name="Blue" displaycolor="#2050D0"/></basematerials>
                <m:colorgroup id="2"><m:color color="#20A040FF"/></m:colorgroup>
                <object id="3" name="Base" type="model" pid="1" pindex="1">\(meshXML([60, 40, 8]) { $0 == 2 || $0 == 3 ? " pid=\"2\" p1=\"0\"" : "" })</object>
                <object id="4" name="Peg" type="model" pid="1" pindex="0">\(meshXML([8, 8, 20]))</object>
                <object id="5" name="Pegs" type="model"><components><component objectid="4" transform="1 0 0 0 1 0 0 0 1 10 16 8"/><component objectid="4" transform="1 0 0 0 1 0 0 0 1 42 16 8"/></components></object>
                </resources><build><item objectid="3"/><item objectid="5"/></build></model>
                """)
    }

    /// As Bambu Studio and OrcaSlicer save a project: the object's meshes in
    /// a file of their own, names and filaments in settings beside it, and a
    /// modifier that is not part of the model.
    package static var bambu3MF: Data {
        threeMF(
            model: """
                \(modelOpen)<resources><object id="8" type="model"><components>
                <component p:path="/3D/Objects/object_1.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
                <component p:path="/3D/Objects/object_1.model" objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 10"/>
                <component p:path="/3D/Objects/object_1.model" objectid="3" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
                </components></object></resources><build><item objectid="8" transform="1 0 0 0 1 0 0 0 1 100 100 0"/></build></model>
                """,
            others: [
                (
                    "3D/Objects/object_1.model",
                    "\(modelOpen)<resources><object id=\"1\" type=\"model\">\(meshXML([30, 30, 10]))</object><object id=\"2\" type=\"model\">\(meshXML([30, 30, 5]))</object><object id=\"3\" type=\"model\">\(meshXML([90, 90, 90]))</object></resources><build/></model>"
                ),
                (
                    "Metadata/model_settings.config",
                    """
                    <?xml version="1.0"?><config><object id="8"><metadata key="name" value="Lamp"/><metadata key="extruder" value="1"/>
                    <part id="1" subtype="normal_part"><metadata key="name" value="Foot"/><metadata key="extruder" value="1"/></part>
                    <part id="2" subtype="normal_part"><metadata key="name" value="Shade"/><metadata key="extruder" value="2"/></part>
                    <part id="3" subtype="modifier_part"><metadata key="name" value="Infill"/></part></object></config>
                    """
                ),
                ("Metadata/project_settings.config", "{\"filament_colour\": [\"#F08020\", \"#40C0E0\"]}"),
            ])
    }

    /// As PrusaSlicer does: one mesh, its parts runs of its triangles.
    package static var prusa3MF: Data {
        let low = box([20, 20, 10]), high = box([20, 20, 5], at: [0, 0, 10])
        let vertices = (low.points + high.points).map { "<vertex x=\"\($0.x)\" y=\"\($0.y)\" z=\"\($0.z)\"/>" }.joined()
        let triangles = (low.triangles + high.triangles.map { $0 &+ 8 }).map { "<triangle v1=\"\($0.x)\" v2=\"\($0.y)\" v3=\"\($0.z)\"/>" }.joined()
        return threeMF(
            model:
                "\(modelOpen)<resources><object id=\"1\" type=\"model\"><mesh><vertices>\(vertices)</vertices><triangles>\(triangles)</triangles></mesh></object></resources><build><item objectid=\"1\"/></build></model>",
            others: [
                (
                    "Metadata/Slic3r_PE_model.config",
                    "<?xml version=\"1.0\"?><config><object id=\"1\"><metadata type=\"object\" key=\"name\" value=\"Tag\"/><volume firstid=\"0\" lastid=\"11\"><metadata type=\"volume\" key=\"name\" value=\"Plate\"/><metadata type=\"volume\" key=\"extruder\" value=\"1\"/></volume><volume firstid=\"12\" lastid=\"23\"><metadata type=\"volume\" key=\"name\" value=\"Letters\"/><metadata type=\"volume\" key=\"extruder\" value=\"2\"/></volume></object></config>"
                ),
                ("Metadata/Slic3r_PE.config", "; extruder_colour = \"\";#00FF00\n; filament_colour = #FF0000;#0000FF\n"),
            ])
    }

    // MARK: A zip

    /// `files` as a zip; `count` and `size` lie about what it holds.
    package static func zip(_ files: [(String, Data)], stored: Bool = false) -> Data {
        var data = Data(), directory = Data()
        for (name, content) in files {
            let packed = stored ? content : (try? (content as NSData).compressed(using: .zlib) as Data) ?? content
            let start = UInt32(data.count)
            var head = Data()
            for value: UInt16 in [20, 0, stored ? 0 : 8, 0, 0] { head.put(value) }
            head.put(crc32(content))
            head.put(UInt32(packed.count))
            head.put(UInt32(content.count))
            head.put(UInt16(name.utf8.count))
            head.put(UInt16(0))
            data.put(UInt32(0x0403_4B50))
            data.append(head)
            data.append(Data(name.utf8))
            data.append(packed)
            directory.put(UInt32(0x0201_4B50))
            directory.put(UInt16(20))
            directory.append(head)
            for value: UInt16 in [0, 0, 0, 0, 0] { directory.put(value) }
            directory.put(start)
            directory.append(Data(name.utf8))
        }
        let start = UInt32(data.count)
        data.append(directory)
        data.put(UInt32(0x0605_4B50))
        for value: UInt16 in [0, 0, UInt16(files.count), UInt16(files.count)] { data.put(value) }
        data.put(UInt32(directory.count))
        data.put(start)
        data.put(UInt16(0))
        return data
    }

    static func crc32(_ data: Data) -> UInt32 {
        var crc: UInt32 = 0xFFFF_FFFF
        for byte in data {
            crc ^= UInt32(byte)
            for _ in 0..<8 { crc = crc & 1 == 1 ? crc >> 1 ^ 0xEDB8_8320 : crc >> 1 }
        }
        return ~crc
    }

    // MARK: glTF

    /// The buffer of `gltf`: a box's points, then its triangles.
    package static var gltfBuffer: Data {
        var data = Data()
        let shape = box([1, 1, 1], at: [-0.5, -0.5, -0.5])
        for point in shape.points { data.put(point) }
        for t in shape.triangles { for index in [t.x, t.y, t.z] { data.put(UInt16(index)) } }
        return data
    }

    /// A table: a flattened wooden box over four of one mesh as legs. Metres,
    /// Y up. `buffer` is the `uri`; nil for a `.glb`'s own.
    package static func gltf(buffer: String? = "table.bin") -> String {
        let legs = [(-0.5, -0.3), (0.5, -0.3), (-0.5, 0.3), (0.5, 0.3)]
        let nodes = legs.enumerated().map { "{\"name\":\"Leg\",\"mesh\":1,\"translation\":[\($1.0),0.35,\($1.1)],\"scale\":[0.06,0.7,0.06]}" }.joined(separator: ",")
        return """
            {"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"name":"Table","children":[1,2,3,4,5]},{"name":"Top","mesh":0,"translation":[0,0.73,0],"scale":[1.2,0.06,0.8]},\(nodes)],
            "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.45,0.2,0.07,1]}},{"pbrMetallicRoughness":{"baseColorFactor":[0.02,0.02,0.03,1]}}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]},{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":1}]}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":8,"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":36,"type":"SCALAR"}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":96},{"buffer":0,"byteOffset":96,"byteLength":72}],
            "buffers":[{\(buffer.map { "\"uri\":\"\($0)\"," } ?? "")"byteLength":168}]}
            """
    }

    package static func glb(json: String = gltf(buffer: nil), buffer: Data = gltfBuffer) -> Data {
        var json = Data(json.utf8), buffer = buffer
        while json.count % 4 != 0 { json.append(0x20) }
        while buffer.count % 4 != 0 { buffer.append(0) }
        var data = Data("glTF".utf8)
        data.put(UInt32(2))
        data.put(UInt32(12 + 8 + json.count + 8 + buffer.count))
        data.put(UInt32(json.count))
        data.append(Data("JSON".utf8))
        data.append(json)
        data.put(UInt32(buffer.count))
        data.append(Data([0x42, 0x49, 0x4E, 0]))
        data.append(buffer)
        return data
    }

    // MARK: USD

    /// A cube on a plate, in centimetres, Z up.
    package static let usda = """
        #usda 1.0
        (
            defaultPrim = "Stand"
            metersPerUnit = 0.01
            upAxis = "Z"
        )

        def Xform "Stand"
        {
            def Mesh "Plate"
            {
                int[] faceVertexCounts = [4, 4, 4, 4, 4, 4]
                int[] faceVertexIndices = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5]
                point3f[] points = [(0, 0, 0), (40, 0, 0), (0, 30, 0), (40, 30, 0), (0, 0, 4), (40, 0, 4), (0, 30, 4), (40, 30, 4)]
                color3f[] primvars:displayColor = [(0.1, 0.3, 0.8)]
                uniform token subdivisionScheme = "none"
            }

            def Mesh "Block"
            {
                int[] faceVertexCounts = [4, 4, 4, 4, 4, 4]
                int[] faceVertexIndices = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5]
                point3f[] points = [(0, 0, 0), (10, 0, 0), (0, 10, 0), (10, 10, 0), (0, 0, 16), (10, 0, 16), (0, 10, 16), (10, 10, 16)]
                color3f[] primvars:displayColor = [(0.9, 0.6, 0.1)]
                uniform token subdivisionScheme = "none"
                double3 xformOp:translate = (15, 10, 4)
                uniform token[] xformOpOrder = ["xformOp:translate"]
            }
        }
        """

    // MARK: STEP, IGES, BREP

    package struct Solid {
        package var name: String
        package var size: SIMD3<Double>
        package var at: SIMD3<Double>
        package var color: SIMD3<Double>

        package init(name: String, size: SIMD3<Double>, at: SIMD3<Double> = .zero, color: SIMD3<Double>) {
            self.name = name
            self.size = size
            self.at = at
            self.color = color
        }
    }

    /// AP214, one product a solid: each a box of planes, named and coloured.
    package static func step(
        _ solids: [Solid] = [
            Solid(name: "Housing", size: [80, 50, 20], color: [0.25, 0.45, 0.7]), Solid(name: "Lid", size: [80, 50, 4], at: [0, 0, 26], color: [0.85, 0.85, 0.8]),
            Solid(name: "Post", size: [10, 10, 40], at: [35, 20, 0], color: [0.9, 0.35, 0.1]),
        ], inches: Bool = false
    ) -> String {
        var lines: [String] = []
        func add(_ entity: String) -> String {
            lines.append("#\(lines.count + 1)=\(entity);")
            return "#\(lines.count)"
        }
        func real(_ value: Double) -> String { value == value.rounded() ? "\(Int(value))." : "\(value)" }
        func triple(_ v: SIMD3<Double>) -> String { "(\(real(v.x)),\(real(v.y)),\(real(v.z)))" }
        func point(_ v: SIMD3<Double>) -> String { add("CARTESIAN_POINT('',\(triple(v)))") }
        func direction(_ v: SIMD3<Double>) -> String { add("DIRECTION('',\(triple(v)))") }
        func axes(_ at: SIMD3<Double>, _ z: SIMD3<Double>, _ x: SIMD3<Double>) -> String { add("AXIS2_PLACEMENT_3D('',\(point(at)),\(direction(z)),\(direction(x)))") }
        let application = add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')")
        _ = add("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,\(application))")
        let context = add("PRODUCT_CONTEXT('',\(application),'mechanical')")
        let design = add("PRODUCT_DEFINITION_CONTEXT('part definition',\(application),'design')")
        let millimetre = add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))")
        var length = millimetre
        if inches {
            let measure = add("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),\(millimetre))")
            let size = add("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)")
            length = add("(CONVERSION_BASED_UNIT('INCH',\(measure))LENGTH_UNIT()NAMED_UNIT(\(size)))")
        }
        let radian = add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))")
        let steradian = add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())")
        let precision = add("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),\(length),'distance_accuracy_value','')")
        let space = add(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((\(precision)))GLOBAL_UNIT_ASSIGNED_CONTEXT((\(length),\(radian),\(steradian)))REPRESENTATION_CONTEXT('Context','3D'))"
        )
        var styled: [String] = []
        for solid in solids {
            let corners = (0..<8).map { solid.at + SIMD3($0 & 1 == 0 ? 0 : solid.size.x, $0 & 2 == 0 ? 0 : solid.size.y, $0 & 4 == 0 ? 0 : solid.size.z) }
            let vertices = corners.map { add("VERTEX_POINT('',\(point($0)))") }
            var edges: [String: String] = [:]
            func edge(_ from: Int, _ to: Int) -> String {
                let (low, high) = (min(from, to), max(from, to))
                let key = "\(low) \(high)"
                let curve =
                    edges[key]
                    ?? {
                        let way = corners[high] - corners[low]
                        let vector = add("VECTOR('',\(direction(way / (way * way).sum().squareRoot())),1.)")
                        let line = add("LINE('',\(point(corners[low])),\(vector))")
                        return add("EDGE_CURVE('',\(vertices[low]),\(vertices[high]),\(line),.T.)")
                    }()
                edges[key] = curve
                return add("ORIENTED_EDGE('',*,*,\(curve),.\(from < to ? "T" : "F").)")
            }
            // Each face's corners, seen from outside.
            let faces: [([Int], SIMD3<Double>)] = [
                ([0, 2, 3, 1], [0, 0, -1]), ([4, 5, 7, 6], [0, 0, 1]), ([0, 1, 5, 4], [0, -1, 0]), ([2, 6, 7, 3], [0, 1, 0]), ([0, 4, 6, 2], [-1, 0, 0]), ([1, 3, 7, 5], [1, 0, 0]),
            ]
            let sides = faces.map { ring, normal -> String in
                let loop = add("EDGE_LOOP('',(\(ring.indices.map { edge(ring[$0], ring[($0 + 1) % 4]) }.joined(separator: ","))))")
                let bound = add("FACE_OUTER_BOUND('',\(loop),.T.)")
                let plane = add("PLANE('',\(axes(corners[ring[0]], normal, normal.x == 0 ? [1, 0, 0] : [0, 1, 0])))")
                return add("ADVANCED_FACE('',(\(bound)),\(plane),.T.)")
            }
            let shell = add("CLOSED_SHELL('',(\(sides.joined(separator: ","))))")
            let body = add("MANIFOLD_SOLID_BREP('\(solid.name)',\(shell))")
            let shape = add("ADVANCED_BREP_SHAPE_REPRESENTATION('\(solid.name)',(\(axes(.zero, [0, 0, 1], [1, 0, 0])),\(body)),\(space))")
            let product = add("PRODUCT('\(solid.name)','\(solid.name)','',(\(context)))")
            _ = add("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(\(product)))")
            let formation = add("PRODUCT_DEFINITION_FORMATION('','',\(product))")
            let definition = add("PRODUCT_DEFINITION('design','',\(formation),\(design))")
            let whole = add("PRODUCT_DEFINITION_SHAPE('','',\(definition))")
            _ = add("SHAPE_DEFINITION_REPRESENTATION(\(whole),\(shape))")
            let color = add("COLOUR_RGB('',\(solid.color.x),\(solid.color.y),\(solid.color.z))")
            let fill = add("FILL_AREA_STYLE('',(\(add("FILL_AREA_STYLE_COLOUR('',\(color))"))))")
            let side = add("SURFACE_SIDE_STYLE('',(\(add("SURFACE_STYLE_FILL_AREA(\(fill))"))))")
            let style = add("PRESENTATION_STYLE_ASSIGNMENT((\(add("SURFACE_STYLE_USAGE(.BOTH.,\(side))"))))")
            styled.append(add("STYLED_ITEM('color',(\(style)),\(body))"))
        }
        _ = add("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',(\(styled.joined(separator: ","))),\(space))")
        return """
            ISO-10303-21;
            HEADER;
            FILE_DESCRIPTION(('made by the tests'),'2;1');
            FILE_NAME('box.step','2026-01-01T00:00:00',(''),(''),'','','');
            FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
            ENDSEC;
            DATA;
            \(lines.joined(separator: "\n"))
            ENDSEC;
            END-ISO-10303-21;

            """
    }

    /// Six ruled surfaces (118), each between two lines (110): a box's sides
    /// as an old surface modeller wrote them.
    package static func iges(_ size: SIMD3<Double> = [30, 20, 10]) -> String {
        let c = (0..<8).map { SIMD3($0 & 1 == 0 ? 0 : size.x, $0 & 2 == 0 ? 0 : size.y, $0 & 4 == 0 ? 0 : size.z) }
        let sides = [(0, 1, 2, 3), (4, 5, 6, 7), (0, 1, 4, 5), (2, 3, 6, 7), (0, 2, 4, 6), (1, 3, 5, 7)]
        var directory: [String] = [], parameters: [String] = []
        func pad(_ text: String, _ width: Int) -> String { String(repeating: " ", count: max(0, width - text.count)) + text }
        func line(_ text: String, _ section: String, _ number: Int) -> String {
            text + String(repeating: " ", count: max(0, 72 - text.count)) + section + pad("\(number)", 7)
        }
        func add(_ type: Int, _ values: String) -> Int {
            let entry = directory.count + 1
            parameters.append(
                "\(type),\(values);".padding(toLength: 64, withPad: " ", startingAt: 0) + pad("\(entry)", 8) + "P" + pad("\(parameters.count + 1)", 7))
            let first = [type, parameters.count, 0, 0, 0, 0, 0, 0].map { pad("\($0)", 8) }.joined() + "00000000"
            let second = [type, 0, 0, 1, 0].map { pad("\($0)", 8) }.joined() + pad("", 32)
            directory.append(line(first, "D", entry))
            directory.append(line(second, "D", entry + 1))
            return entry
        }
        func edge(_ a: Int, _ b: Int) -> Int { add(110, [c[a].x, c[a].y, c[a].z, c[b].x, c[b].y, c[b].z].map { "\($0)" }.joined(separator: ",")) }
        for side in sides {
            let from = edge(side.0, side.1), to = edge(side.2, side.3)
            _ = add(118, "\(from),\(to),0,0")
        }
        let global = [
            line("1H,,1H;,3Hbox,7Hbox.igs,5Htests,5Htests,32,38,6,308,15,3Hbox,1.,2,2HMM,1,", "G", 1),
            line("0.01,15H20260101.000000,1.E-06,100.,5Htests,5Htests,11,0,;", "G", 2),
        ]
        let end = "S" + pad("1", 7) + "G" + pad("2", 7) + "D" + pad("\(directory.count)", 7) + "P" + pad("\(parameters.count)", 7)
        return ([line("made by the tests", "S", 1)] + global + directory + parameters + [line(end, "T", 1)]).joined(separator: "\n") + "\n"
    }

    /// OpenCASCADE's own text: one square of a plane, 20 × 10.
    package static let brep = """
        DBRep_DrawableShape

        CASCADE Topology V1, (c) Matra-Datavision
        Locations 0
        Curve2ds 0
        Curves 4
        1 0 0 0 1 0 0
        1 20 0 0 0 1 0
        1 0 10 0 1 0 0
        1 0 0 0 0 1 0
        Polygon3D 0
        PolygonOnTriangulations 0
        Surfaces 1
        1 0 0 0 0 0 1 1 0 0 0 1 0
        Triangulations 0

        TShapes 10
        Ve
        1e-07
        0 0 0
        0 0

        0101101
        *
        Ve
        1e-07
        20 0 0
        0 0

        0101101
        *
        Ed
         1e-07 1 1 0
        1  1 0 0 20
        0

        0101000
        +10 0 -9 0 *
        Ve
        1e-07
        20 10 0
        0 0

        0101101
        *
        Ed
         1e-07 1 1 0
        1  2 0 0 10
        0

        0101000
        +9 0 -7 0 *
        Ve
        1e-07
        0 10 0
        0 0

        0101101
        *
        Ed
         1e-07 1 1 0
        1  3 0 0 20
        0

        0101000
        +5 0 -7 0 *
        Ed
         1e-07 1 1 0
        1  4 0 0 10
        0

        0101000
        +10 0 -5 0 *
        Wi

        0101000
        +8 0 +6 0 -4 0 -3 0 *
        Fa
        0  1e-07 1 0

        0111000
        +2 0 *

        +1 0 

        """

    // MARK: All of them

    /// One of each in `folder`, by name: what the scenario opens.
    @discardableResult package static func write(to folder: URL) throws -> [URL] {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let files: [(String, Data)] = [
            ("two-blocks.stl", binarySTL), ("bracket.stl", asciiSTL()), ("pegs.3mf", threeMF), ("lamp.3mf", bambu3MF), ("tag.3mf", prusa3MF), ("housing.step", Data(step().utf8)),
            ("surfaces.igs", Data(iges().utf8)), ("square.brep", Data(brep.utf8)), ("tower.obj", Data(obj.utf8)), ("paint.mtl", Data(mtl.utf8)), ("checks.png", checks),
            ("colours.ply", ply(binary: true)),
            ("table.gltf", Data(gltf().utf8)), ("table.bin", gltfBuffer), ("table.glb", glb()), ("stand.usda", Data(usda.utf8)),
            // USD's own package: a zip of files stored as they are, each from a multiple of 64 bytes.
            ("stand.usdz", usdz),
        ]
        return try files.map { name, data in
            let url = folder.appendingPathComponent(name)
            try data.write(to: url)
            return url
        }
    }

    package static var usdz: Data {
        // The name's length sets where the one file starts: 30 + 34 = 64.
        zip([(String(repeating: "s", count: 29) + ".usda", Data(usda.utf8))], stored: true)
    }
}

extension Data {
    fileprivate mutating func put(_ value: UInt32) { Swift.withUnsafeBytes(of: value.littleEndian) { append(contentsOf: $0) } }
    fileprivate mutating func put(_ value: UInt16) { Swift.withUnsafeBytes(of: value.littleEndian) { append(contentsOf: $0) } }
    fileprivate mutating func put(_ value: SIMD3<Float>) {
        for part in [value.x, value.y, value.z] { put(part.bitPattern) }
    }
}
#endif
