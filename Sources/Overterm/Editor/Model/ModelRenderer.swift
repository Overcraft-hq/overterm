import CoreGraphics
import Foundation
import Metal
import OvertermModelKit
import simd

/// How a scene is shown: what the toolbar, the parts list and the theme say.
package struct ModelLook: Equatable, Sendable {
    package var hidden: Set<Int> = []
    package var edges = true
    package var wireframe = false
    package var grid = true
    /// The ground behind it, its lines and its grid's, in sRGB.
    package var ground = SIMD3<Float>(repeating: 1)
    package var isDark = false

    package init() {}
}

/// Draws a scene once, into whatever is given it: the view's drawable, or a
/// picture.
package enum ModelRenderer {
    /// As the shaders' `Frame`.
    private struct Frame {
        var projection: simd_float4x4
        var eye: SIMD4<Float>
        var back: SIMD4<Float>
        var key: SIMD4<Float>
        var fill: SIMD4<Float>
        var ink: SIMD4<Float>
        var view: SIMD4<Float>
        var grid: SIMD4<Float>
        var gridColor: SIMD4<Float>
        var center: SIMD4<Float>
    }

    /// As the shaders' `Item`.
    private struct Item {
        var place: simd_float4x4
        var turn: simd_float4x4
        var color: SIMD4<Float>
        var has: SIMD4<UInt32>
    }

    /// A part the file gives no colour: a light steel, clear of both grounds.
    static let plain = ModelColor.pack(0.66, 0.70, 0.76)

    static func linear(_ value: Float) -> Float { value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4) }
    static func linear(_ color: UInt32) -> SIMD4<Float> {
        SIMD4(linear(Float(color & 0xFF) / 255), linear(Float(color >> 8 & 0xFF) / 255), linear(Float(color >> 16 & 0xFF) / 255), 1)
    }

    package static func clear(_ look: ModelLook) -> MTLClearColor {
        MTLClearColor(red: Double(linear(look.ground.x)), green: Double(linear(look.ground.y)), blue: Double(linear(look.ground.z)), alpha: 1)
    }

    /// Its grid's step, in the file's unit.
    package static func gridStep(_ scene: ModelScene) -> Float {
        let size = scene.standing(scene.bounds).size
        return ModelGrid.step(for: max(size.x, size.y, size.z * 0.5))
    }

    package static func draw(
        _ scene: ModelScene, camera: ModelCamera, look: ModelLook, size: CGSize, scale: CGFloat, into pass: MTLRenderPassDescriptor, _ commands: any MTLCommandBuffer
    ) {
        guard size.width >= 1, size.height >= 1, let encoder = commands.makeRenderCommandEncoder(descriptor: pass) else { return }
        defer { encoder.endEncoding() }
        let gpu = scene.gpu
        let bounds = scene.standing(scene.bounds)
        let center = bounds.center
        let radius = max(length(bounds.size) / 2, .leastNormalMagnitude * 1e6)
        let reach = radius * 4
        let (right, up, back) = camera.axes
        let key = normalize(back * 0.62 + up * 0.62 - right * 0.48), fill = normalize(back * 0.5 - up * 0.25 + right * 0.8)
        let ink: SIMD4<Float> = look.isDark ? SIMD4(0.012, 0.014, 0.018, 0.92) : SIMD4(0.03, 0.035, 0.045, 0.85)
        let grid: SIMD4<Float> = look.isDark ? SIMD4(0.55, 0.6, 0.68, 0.13) : SIMD4(0.12, 0.14, 0.18, 0.4)
        var frame = Frame(
            projection: camera.matrix(aspect: Float(size.width / size.height), center: center, radius: look.grid ? reach * 1.5 : radius * 1.02),
            eye: SIMD4(camera.eye, camera.isOrthographic ? 0 : 1), back: SIMD4(back, radius), key: SIMD4(key, 0), fill: SIMD4(fill, 0),
            ink: look.wireframe && look.isDark ? SIMD4(0.8, 0.84, 0.9, 1) : ink, view: SIMD4(Float(size.width), Float(size.height), Float(scale), look.wireframe ? 1 : 0),
            grid: SIMD4(gridStep(scene), bounds.min.z - radius * 0.0015, reach, 1), gridColor: grid, center: SIMD4(center, look.isDark ? 0.035 : 0.012))
        encoder.setVertexBytes(&frame, length: MemoryLayout<Frame>.stride, index: 0)
        encoder.setFragmentBytes(&frame, length: MemoryLayout<Frame>.stride, index: 0)
        encoder.setCullMode(.none)
        encoder.setDepthStencilState(gpu.solid)
        encoder.setRenderPipelineState(look.wireframe ? gpu.wireframe : gpu.surface)
        let shown = scene.bodies.filter { !look.hidden.contains($0.part) }
        /// Over a picture or a colour a point, a colour of its own tints.
        func paints(_ mesh: ModelScene.Mesh) -> Bool { mesh.texture != nil || mesh.pointColors != nil }
        func item(_ body: ModelScene.Body, _ mesh: ModelScene.Mesh) -> Item {
            let color = body.color ?? mesh.color
            return Item(
                place: body.place, turn: body.turn, color: color.map(linear) ?? (paints(mesh) ? SIMD4(repeating: 1) : linear(plain)),
                has: SIMD4(mesh.normals == nil ? 0 : 1, mesh.texture == nil ? 0 : 1, mesh.pointColors == nil ? 0 : 1, mesh.triangleColors == nil ? 0 : 1))
        }
        for body in shown {
            guard let mesh = scene.meshes[body.mesh] else { continue }
            var item = item(body, mesh)
            encoder.setVertexBytes(&item, length: MemoryLayout<Item>.stride, index: 1)
            encoder.setFragmentBytes(&item, length: MemoryLayout<Item>.stride, index: 1)
            encoder.setVertexBuffer(mesh.points, offset: 0, index: 2)
            encoder.setVertexBuffer(mesh.corners, offset: 0, index: 3)
            encoder.setVertexBuffer(mesh.normals ?? gpu.nothing, offset: 0, index: 4)
            encoder.setVertexBuffer(mesh.uvs ?? gpu.nothing, offset: 0, index: 5)
            encoder.setVertexBuffer(mesh.pointColors ?? gpu.nothing, offset: 0, index: 6)
            encoder.setVertexBuffer(mesh.triangleColors ?? gpu.nothing, offset: 0, index: 7)
            encoder.setFragmentTexture(mesh.texture.map { scene.textures[$0] } ?? gpu.white, index: 0)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: mesh.cornerCount)
        }
        encoder.setDepthStencilState(gpu.behind)
        if look.grid {
            encoder.setRenderPipelineState(gpu.grid)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 6)
        }
        guard look.edges, !look.wireframe else { return }
        encoder.setRenderPipelineState(gpu.edges)
        for body in shown {
            guard let mesh = scene.meshes[body.mesh], let edges = mesh.edges else { continue }
            var item = item(body, mesh)
            // Dark lines, but over a dark part light ones.
            let isDark = !paints(mesh) && dot(item.color.xyz, SIMD3(0.21, 0.72, 0.07)) < 0.06
            item.color = isDark ? SIMD4(0.5, 0.54, 0.6, 0.55) : ink
            encoder.setVertexBytes(&item, length: MemoryLayout<Item>.stride, index: 1)
            encoder.setFragmentBytes(&item, length: MemoryLayout<Item>.stride, index: 1)
            encoder.setVertexBuffer(mesh.points, offset: 0, index: 2)
            encoder.setVertexBuffer(edges, offset: 0, index: 3)
            encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: mesh.edgeCount * 6)
        }
    }

    /// One picture of the scene: the tests', and a scenario's timing.
    package static func image(_ scene: ModelScene, camera: ModelCamera, look: ModelLook, width: Int, height: Int) -> CGImage? {
        let device = scene.gpu.device
        func texture(_ format: MTLPixelFormat, samples: Int, _ usage: MTLTextureUsage, _ storage: MTLStorageMode) -> (any MTLTexture)? {
            let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: width, height: height, mipmapped: false)
            descriptor.textureType = samples > 1 ? .type2DMultisample : .type2D
            descriptor.sampleCount = samples
            descriptor.usage = usage
            descriptor.storageMode = storage
            return device.makeTexture(descriptor: descriptor)
        }
        guard let many = texture(ModelGPU.color, samples: ModelGPU.samples, .renderTarget, .private),
            let depth = texture(ModelGPU.depth, samples: ModelGPU.samples, .renderTarget, .private),
            let one = texture(ModelGPU.color, samples: 1, [.renderTarget, .shaderRead], .shared), let commands = scene.gpu.queue.makeCommandBuffer()
        else { return nil }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = many
        pass.colorAttachments[0].resolveTexture = one
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .multisampleResolve
        pass.colorAttachments[0].clearColor = clear(look)
        pass.depthAttachment.texture = depth
        pass.depthAttachment.loadAction = .clear
        pass.depthAttachment.storeAction = .dontCare
        pass.depthAttachment.clearDepth = 1
        draw(scene, camera: camera, look: look, size: CGSize(width: width, height: height), scale: 2, into: pass, commands)
        commands.commit()
        commands.waitUntilCompleted()
        guard commands.status == .completed else { return nil }
        var bytes = Data(count: width * height * 4)
        bytes.withUnsafeMutableBytes { one.getBytes($0.baseAddress!, bytesPerRow: width * 4, from: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0) }
        guard let provider = CGDataProvider(data: bytes as CFData), let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        return CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4, space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue), provider: provider, decode: nil,
            shouldInterpolate: false, intent: .defaultIntent)
    }
}
