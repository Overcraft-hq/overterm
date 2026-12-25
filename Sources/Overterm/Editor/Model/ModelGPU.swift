import Foundation
import Metal
import OvertermModelKit
import simd

/// The device and the pipelines every 3D preview draws with, made once.
package final class ModelGPU: @unchecked Sendable {
    package let device: any MTLDevice
    let queue: any MTLCommandQueue
    let surface: any MTLRenderPipelineState
    /// The same surface as its triangles' lines alone.
    let wireframe: any MTLRenderPipelineState
    let edges: any MTLRenderPipelineState
    let grid: any MTLRenderPipelineState
    let solid: any MTLDepthStencilState
    /// Hidden by what is in front, hiding nothing.
    let behind: any MTLDepthStencilState
    /// Bound where a mesh has no such array.
    let nothing: any MTLBuffer
    let white: any MTLTexture

    static let color = MTLPixelFormat.bgra8Unorm_srgb
    static let depth = MTLPixelFormat.depth32Float
    static let samples = 4

    private static let made: Result<ModelGPU, ModelError> = Result { () throws(ModelError) in try ModelGPU() }

    /// Compiles the shaders the first time: off the main thread.
    package static func shared() throws -> ModelGPU { try made.get() }

    private init() throws(ModelError) {
        let refusal = ModelError("This Mac's graphics can't draw 3D here (no Metal device).")
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue() else { throw refusal }
        do {
            let library = try device.makeLibrary(source: ModelShaders.source, options: nil)
            func pipeline(_ vertex: String, _ fragment: String, blends: Bool, coverage: Bool = false) throws -> any MTLRenderPipelineState {
                let descriptor = MTLRenderPipelineDescriptor()
                descriptor.vertexFunction = library.makeFunction(name: vertex)
                descriptor.fragmentFunction = library.makeFunction(name: fragment)
                descriptor.rasterSampleCount = Self.samples
                descriptor.depthAttachmentPixelFormat = Self.depth
                descriptor.isAlphaToCoverageEnabled = coverage
                let color = descriptor.colorAttachments[0]!
                color.pixelFormat = Self.color
                if blends {
                    color.isBlendingEnabled = true
                    color.sourceRGBBlendFactor = .sourceAlpha
                    color.destinationRGBBlendFactor = .oneMinusSourceAlpha
                    // What is behind the view is opaque and stays so.
                    color.sourceAlphaBlendFactor = .zero
                    color.destinationAlphaBlendFactor = .one
                } else if coverage {
                    color.writeMask = [.red, .green, .blue]
                }
                return try device.makeRenderPipelineState(descriptor: descriptor)
            }
            surface = try pipeline("surfaceVertex", "surfaceFragment", blends: false)
            wireframe = try pipeline("surfaceVertex", "surfaceFragment", blends: false, coverage: true)
            edges = try pipeline("edgeVertex", "edgeFragment", blends: true)
            grid = try pipeline("gridVertex", "gridFragment", blends: true)
        } catch {
            throw ModelError("The 3D view couldn't be prepared: \(error.localizedDescription)")
        }
        func depth(writes: Bool) -> (any MTLDepthStencilState)? {
            let descriptor = MTLDepthStencilDescriptor()
            descriptor.depthCompareFunction = .lessEqual
            descriptor.isDepthWriteEnabled = writes
            return device.makeDepthStencilState(descriptor: descriptor)
        }
        let flat = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: 1, height: 1, mipmapped: false)
        guard let solid = depth(writes: true), let behind = depth(writes: false), let nothing = device.makeBuffer(length: 256), let white = device.makeTexture(descriptor: flat)
        else { throw refusal }
        white.replace(region: MTLRegionMake2D(0, 0, 1, 1), mipmapLevel: 0, withBytes: [UInt8](repeating: 255, count: 4), bytesPerRow: 4)
        self.device = device
        self.queue = queue
        self.solid = solid
        self.behind = behind
        self.nothing = nothing
        self.white = white
    }
}

/// A model on the GPU, and what is said of it: its arrays are the GPU's from
/// here, no copy of them kept. Made off the main thread.
package final class ModelScene: @unchecked Sendable {
    struct Mesh {
        var points: any MTLBuffer
        var corners: any MTLBuffer
        var cornerCount: Int
        var normals: (any MTLBuffer)?
        var uvs: (any MTLBuffer)?
        var pointColors: (any MTLBuffer)?
        var triangleColors: (any MTLBuffer)?
        var edges: (any MTLBuffer)?
        var edgeCount: Int
        var color: UInt32?
        var texture: Int?
    }

    struct Body {
        var mesh: Int
        var part: Int
        var place: simd_float4x4
        var turn: simd_float4x4
        var color: UInt32?
    }

    package let format: ModelFormat
    package let unit: ModelUnit?
    package let up: Model3D.UpAxis
    package let parts: [Model3D.Part]
    package let shells: Int?
    package let notes: [String]
    package let triangles: Int
    package let edgeCount: Int
    /// In the file's own axes.
    package let bounds: Model3D.Bounds
    /// The GPU's memory it takes.
    package let bytes: Int
    let meshes: [Mesh?]
    let bodies: [Body]
    let textures: [any MTLTexture]
    let gpu: ModelGPU

    package init(_ model: Model3D, gpu: ModelGPU) throws {
        guard let bounds = model.bounds else { throw ModelError("Nothing to show: this \(model.format.name) file has no surfaces.") }
        let full = ModelError("There isn't enough graphics memory to show this model.")
        var bytes = 0
        func buffer<T>(_ values: [T]) throws -> (any MTLBuffer)? {
            guard !values.isEmpty else { return nil }
            let length = values.count * MemoryLayout<T>.stride
            guard length <= gpu.device.maxBufferLength, let buffer = values.withUnsafeBytes({ gpu.device.makeBuffer(bytes: $0.baseAddress!, length: length) }) else { throw full }
            bytes += length
            return buffer
        }
        meshes = try model.meshes.map { mesh in
            guard let points = try buffer(mesh.positions), let corners = try buffer(mesh.indices) else { return nil }
            return Mesh(
                points: points, corners: corners, cornerCount: mesh.indices.count, normals: try buffer(mesh.normals), uvs: try buffer(mesh.uvs),
                pointColors: try buffer(mesh.vertexColors), triangleColors: try buffer(mesh.triangleColors), edges: try buffer(mesh.edges), edgeCount: mesh.edges.count / 2,
                color: mesh.color, texture: mesh.texture)
        }
        let stand = Self.stand(model.up)
        bodies = model.instances.map { instance in
            let c = instance.transform.columns
            let own = simd_float4x4(
                SIMD4(c[0], c[1], c[2], c[3]), SIMD4(c[4], c[5], c[6], c[7]), SIMD4(c[8], c[9], c[10], c[11]), SIMD4(c[12], c[13], c[14], c[15]))
            let place = stand * own
            // A normal turns by the inverse's transpose — the cofactors, which
            // a flattened body has too.
            let (x, y, z) = (place.columns.0.xyz, place.columns.1.xyz, place.columns.2.xyz)
            let turn = simd_float4x4(SIMD4(cross(y, z), 0), SIMD4(cross(z, x), 0), SIMD4(cross(x, y), 0), SIMD4(0, 0, 0, 1))
            return Body(mesh: instance.mesh, part: instance.part, place: place, turn: turn, color: instance.color)
        }
        textures = try model.textures.map { picture in
            let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm_srgb, width: picture.width, height: picture.height, mipmapped: true)
            guard let texture = gpu.device.makeTexture(descriptor: descriptor) else { throw full }
            picture.rgba.withUnsafeBytes {
                texture.replace(region: MTLRegionMake2D(0, 0, picture.width, picture.height), mipmapLevel: 0, withBytes: $0.baseAddress!, bytesPerRow: picture.width * 4)
            }
            bytes += picture.rgba.count * 4 / 3
            return texture
        }
        if textures.contains(where: { $0.mipmapLevelCount > 1 }), let commands = gpu.queue.makeCommandBuffer(), let encoder = commands.makeBlitCommandEncoder() {
            for texture in textures where texture.mipmapLevelCount > 1 { encoder.generateMipmaps(for: texture) }
            encoder.endEncoding()
            commands.commit()
        }
        format = model.format
        unit = model.unit
        up = model.up
        parts = model.parts
        shells = model.shells
        notes = model.notes
        triangles = model.triangleCount
        edgeCount = model.instances.reduce(0) { $0 + model.meshes[$1.mesh].edges.count / 2 }
        self.bounds = bounds
        self.bytes = bytes
        self.gpu = gpu
    }

    /// The file's axes to the scene's, whose Z is up.
    static func stand(_ up: Model3D.UpAxis) -> simd_float4x4 {
        up == .z ? matrix_identity_float4x4 : simd_float4x4(SIMD4(1, 0, 0, 0), SIMD4(0, 0, 1, 0), SIMD4(0, -1, 0, 0), SIMD4(0, 0, 0, 1))
    }

    /// The parts not in `hidden`, in the file's axes; all of them when none shows.
    package func bounds(without hidden: Set<Int>) -> Model3D.Bounds {
        parts.indices.filter { !hidden.contains($0) }.compactMap { parts[$0].bounds }.reduce(nil as Model3D.Bounds?) { $0?.union($1) ?? $1 } ?? bounds
    }

    /// The same as the scene stands.
    package func standing(_ bounds: Model3D.Bounds) -> Model3D.Bounds {
        guard up == .y else { return bounds }
        return .init(min: SIMD3(bounds.min.x, -bounds.max.z, bounds.min.y), max: SIMD3(bounds.max.x, -bounds.min.z, bounds.max.y))
    }

    /// Whether its outline says more than it hides: a machined part's does,
    /// a scanned one's is a tangle.
    package var isPlainlyEdged: Bool { edgeCount > 0 && Double(edgeCount) < Double(triangles) * 0.6 || triangles < 2000 }
}

extension SIMD4 where Scalar == Float {
    var xyz: SIMD3<Float> { SIMD3(x, y, z) }
}
