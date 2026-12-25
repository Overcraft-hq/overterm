import Foundation
import JavaScriptCore
import OvertermModelKit

/// STEP, IGES and BREP through OpenCASCADE: occt-import-js, its WebAssembly
/// build (Scripts/fetch-occt.sh, Resources/cad), run in JavaScriptCore. The
/// WebAssembly can touch no memory but its own, whatever a file makes
/// OpenCASCADE do, and its two files stand beside the app's others, where a
/// build of one's own can take their place, as its licence asks.
struct CADEngine {
    private let script: String
    private let code: Data

    init?(folder: String) {
        let folder = URL(fileURLWithPath: folder, isDirectory: true)
        guard let script = try? String(contentsOf: folder.appendingPathComponent("occt-import-js.js"), encoding: .utf8),
            let code = try? Data(contentsOf: folder.appendingPathComponent("occt-import-js.wasm"))
        else { return nil }
        self.script = script
        self.code = code
    }

    func read(_ data: Data, _ format: ModelFormat, _ limits: ModelLimits) throws -> Model3D {
        guard let context = JSContext() else { throw ModelError("The CAD reader couldn't start.") }
        context.exceptionHandler = { context, error in context?.exception = error }
        // OpenCASCADE talks to a console about every entity it doesn't know.
        context.evaluateScript("var console = { log() {}, warn() {}, error() {}, info() {}, debug() {} };")
        context.evaluateScript(script)
        context.setObject(try buffer(code, context), forKeyedSubscript: "overtermCode" as NSString)
        context.evaluateScript(
            """
            var overtermEngine = null, overtermError = null;
            occtimportjs({
              wasmBinary: overtermCode,
              instantiateWasm(imports, done) {
                const module = new WebAssembly.Module(overtermCode);
                const instance = new WebAssembly.Instance(module, imports);
                done(instance, module);
                return instance.exports;
              },
            }).then((engine) => { overtermEngine = engine; }, (error) => { overtermError = String(error); });
            """)
        guard context.exception == nil, let engine = context.objectForKeyedSubscript("overtermEngine"), engine.isObject else {
            throw ModelError("The CAD reader couldn't start.")
        }
        let unit = Self.unit(data, format)
        context.setObject(try buffer(data, context), forKeyedSubscript: "overtermFile" as NSString)
        context.setObject(unit?.rawValue ?? "millimeter", forKeyedSubscript: "overtermUnit" as NSString)
        // Arrays of doubles made flat here, a mesh at a time: read one number
        // at a time from Swift they took longer than the reading.
        let call = format == .step ? "ReadStepFile" : format == .iges ? "ReadIgesFile" : "ReadBrepFile"
        let answer = context.evaluateScript(
            """
            (() => {
              const read = overtermEngine.\(call)(new Uint8Array(overtermFile), { linearUnit: overtermUnit });
              if (!read || !read.success) return null;
              const names = [];
              const walk = (node, above, depth) => {
                const name = node.name || above;
                for (const mesh of node.meshes || []) names[mesh] = name;
                if (depth < 200) for (const child of node.children || []) walk(child, name, depth + 1);
              };
              if (read.root) walk(read.root, '', 0);
              return read.meshes.map((mesh, at) => {
                const count = mesh.index.array.length / 3;
                let faces = null;
                for (const face of mesh.brep_faces || []) {
                  if (!face.color) continue;
                  if (!faces) faces = new Float32Array(count * 3).fill(-1);
                  for (let t = face.first; t <= face.last && t < count; t++) faces.set(face.color, t * 3);
                }
                const out = {
                  name: mesh.name || names[at] || '',
                  color: mesh.color || null,
                  positions: Float32Array.from(mesh.attributes.position.array),
                  normals: mesh.attributes.normal ? Float32Array.from(mesh.attributes.normal.array) : null,
                  indices: Uint32Array.from(mesh.index.array),
                  faces,
                };
                read.meshes[at] = null;
                return out;
              });
            })()
            """)
        guard context.exception == nil else { throw ModelError("This \(format.name) file can't be read: OpenCASCADE gave up on it.") }
        guard let answer, answer.isArray, let count = answer.forProperty("length")?.toInt32(), count > 0 else {
            throw ModelError("Nothing to show: no shapes could be read from this \(format.name) file.")
        }
        guard count <= limits.parts else { throw ModelError("Too many parts to show here: more than \(ModelLimits.grouped(limits.parts)).") }
        var model = Model3D(format: format, unit: unit)
        var triangles = 0
        for index in 0..<Int(count) {
            guard let item = answer.atIndex(index) else { continue }
            var mesh = Model3D.Mesh()
            mesh.positions = numbers(item, "positions", Float.self, context)
            mesh.normals = numbers(item, "normals", Float.self, context)
            mesh.indices = numbers(item, "indices", UInt32.self, context)
            triangles += mesh.triangleCount
            try limits.check(triangles: triangles)
            if let color = item.forProperty("color"), color.isArray, let parts = color.toArray() as? [Double], parts.count >= 3 {
                mesh.color = ModelColor.packLinear(parts[0], parts[1], parts[2])
            }
            let faces = numbers(item, "faces", Float.self, context)
            if faces.count == mesh.indices.count {
                mesh.triangleColors = (0..<mesh.triangleCount).map {
                    faces[$0 * 3] < 0 ? 0 : ModelColor.packLinear(Double(faces[$0 * 3]), Double(faces[$0 * 3 + 1]), Double(faces[$0 * 3 + 2]))
                }
            }
            model.instances.append(.init(mesh: model.meshes.count, part: model.parts.count))
            model.parts.append(.init(name: item.forProperty("name")?.toString() ?? ""))
            model.meshes.append(mesh)
        }
        return try model.finished(limits)
    }

    /// The file's own, where OpenCASCADE can answer in it; millimetres, its
    /// own measure, where the file's is another or can't be told; none for a
    /// BREP, which says none.
    private static func unit(_ data: Data, _ format: ModelFormat) -> ModelUnit? {
        guard format != .brep else { return nil }
        let said = data.withUnsafeBytes { format == .step ? CADFacts.stepUnit($0) : CADFacts.igesUnit($0) }
        switch said {
        case .millimeter, .centimeter, .meter, .inch, .foot: return said
        default: return .millimeter
        }
    }

    private func buffer(_ data: Data, _ context: JSContext) throws -> JSValue {
        let bytes = UnsafeMutableRawPointer.allocate(byteCount: max(data.count, 1), alignment: 16)
        data.copyBytes(to: UnsafeMutableRawBufferPointer(start: bytes, count: data.count))
        guard
            let object = JSObjectMakeArrayBufferWithBytesNoCopy(context.jsGlobalContextRef, bytes, data.count, { bytes, _ in bytes?.deallocate() }, nil, nil),
            let value = JSValue(jsValueRef: object, in: context)
        else { throw ModelError("The CAD reader ran out of memory.") }
        return value
    }

    private func numbers<T>(_ item: JSValue, _ name: String, _: T.Type, _ context: JSContext) -> [T] {
        guard let value = item.forProperty(name), value.isObject, let object = JSValueToObject(context.jsGlobalContextRef, value.jsValueRef, nil),
            let bytes = JSObjectGetTypedArrayBytesPtr(context.jsGlobalContextRef, object, nil)
        else { return [] }
        let count = JSObjectGetTypedArrayLength(context.jsGlobalContextRef, object, nil)
        let start = bytes + JSObjectGetTypedArrayByteOffset(context.jsGlobalContextRef, object, nil)
        return [T](unsafeUninitializedCapacity: count) { buffer, made in
            if count > 0 { memcpy(buffer.baseAddress!, start, count * MemoryLayout<T>.stride) }
            made = count
        }
    }
}
