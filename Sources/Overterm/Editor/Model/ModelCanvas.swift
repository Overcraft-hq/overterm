import AppKit
import Combine
import MetalKit
import OvertermModelKit
import SwiftUI
import simd

/// The picture itself: drawn when something of it changed, never while it is
/// still or hidden. Drag to orbit, ⇧-drag or the right button to pan; two
/// fingers pan, a wheel and a pinch zoom towards the pointer.
package final class ModelCanvas: MTKView, MTKViewDelegate {
    package private(set) var preview: ModelPreview?
    private var theme: ChromeTheme?
    private var name = ""
    private var watching: Set<AnyCancellable> = []
    /// Drawn so far: a check that a still picture costs nothing.
    package private(set) var frames = 0
    /// How long the GPU took over the last one, in seconds.
    package private(set) var lastFrame: Double = 0

    package init(device: any MTLDevice) {
        super.init(frame: .zero, device: device)
        colorPixelFormat = ModelGPU.color
        depthStencilPixelFormat = ModelGPU.depth
        depthStencilStorageMode = .memoryless
        sampleCount = ModelGPU.samples
        clearDepth = 1
        isPaused = true
        enableSetNeedsDisplay = true
        autoResizeDrawable = true
        framebufferOnly = true
        colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        delegate = self
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityRoleDescription("3D model")
        setAccessibilityIdentifier("editorModel")
    }

    @available(*, unavailable) required init(coder: NSCoder) { fatalError("init(coder:)") }

    func show(_ preview: ModelPreview, theme: ChromeTheme, name: String) {
        self.name = name
        guard self.preview !== preview || self.theme !== theme else { return }
        self.preview = preview
        self.theme = theme
        watching.removeAll()
        // Each says so before it changes; the draw comes after.
        for change in [preview.objectWillChange, preview.viewpoint.objectWillChange, theme.objectWillChange] {
            change.sink { [weak self] _ in self?.needsDisplay = true }.store(in: &watching)
        }
        needsDisplay = true
    }

    /// Nothing held by a view SwiftUI takes down: the model goes with its tab.
    func letGo() {
        watching.removeAll()
        preview = nil
        theme = nil
        releaseDrawables()
    }

    package func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {
        guard size.width > 0, size.height > 0 else { return }
        // Not while SwiftUI lays it out.
        let aspect = Float(size.width / size.height)
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated { self?.preview?.laidOut(aspect: aspect) }
        }
    }

    package func draw(in view: MTKView) {
        guard let preview, let theme, window != nil, !isHiddenOrHasHiddenAncestor else { return }
        let look = preview.look(theme)
        clearColor = ModelRenderer.clear(look)
        guard let pass = currentRenderPassDescriptor, let drawable = currentDrawable, let commands = preview.scene.gpu.queue.makeCommandBuffer() else { return }
        ModelRenderer.draw(
            preview.scene, camera: preview.viewpoint.camera, look: look, size: drawableSize, scale: window?.backingScaleFactor ?? 2, into: pass, commands)
        commands.present(drawable)
        commands.addCompletedHandler(Self.timing(self))
        commands.commit()
        frames += 1
    }

    /// Built here, nonisolated: Metal answers on its own queue.
    private nonisolated static func timing(_ canvas: ModelCanvas) -> @Sendable (any MTLCommandBuffer) -> Void {
        { [weak canvas] commands in
            let took = commands.gpuEndTime - commands.gpuStartTime
            DispatchQueue.main.async { MainActor.assumeIsolated { canvas?.lastFrame = took } }
        }
    }

    package override func accessibilityLabel() -> String? { preview?.spoken(name) }
    package override func accessibilityHelp() -> String? { "Arrow keys turn it, plus and minus zoom, F fits it to the view." }

    // MARK: The pointer

    package override var acceptsFirstResponder: Bool { true }
    package override var mouseDownCanMoveWindow: Bool { false }
    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    package override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        if event.clickCount == 2 { preview?.fit() }
    }

    package override func mouseDragged(with event: NSEvent) {
        event.modifierFlags.contains(.shift) ? pan(event.deltaX, event.deltaY) : orbit(event.deltaX, event.deltaY)
    }

    package override func rightMouseDown(with event: NSEvent) { window?.makeFirstResponder(self) }
    package override func rightMouseDragged(with event: NSEvent) { pan(event.deltaX, event.deltaY) }
    package override func otherMouseDragged(with event: NSEvent) { pan(event.deltaX, event.deltaY) }

    package override func scrollWheel(with event: NSEvent) {
        // Two fingers pan — with ⌘ or ⌥ they zoom, as a wheel does.
        if event.hasPreciseScrollingDeltas, event.modifierFlags.isDisjoint(with: [.command, .option]) {
            pan(event.scrollingDeltaX, event.scrollingDeltaY)
        } else {
            let step = event.hasPreciseScrollingDeltas ? event.scrollingDeltaY * 0.01 : event.scrollingDeltaY * 0.12
            preview?.zoom(exp(Float(min(max(step, -1), 1))), at: place(event))
        }
    }

    package override func magnify(with event: NSEvent) { preview?.zoom(Float(1 + event.magnification), at: place(event)) }
    package override func smartMagnify(with event: NSEvent) { preview?.fit() }

    private func orbit(_ x: CGFloat, _ y: CGFloat) {
        let height = Float(bounds.height)
        preview?.change { $0.orbit(Float(x), Float(y), height: height) }
    }

    private func pan(_ x: CGFloat, _ y: CGFloat) {
        let height = Float(bounds.height)
        preview?.change { $0.pan(Float(x), Float(y), height: height) }
    }

    /// Where the pointer is, from the middle, in halves of the height.
    private func place(_ event: NSEvent) -> SIMD2<Float> {
        guard bounds.height > 0 else { return .zero }
        let point = convert(event.locationInWindow, from: nil)
        let y = isFlipped ? bounds.midY - point.y : point.y - bounds.midY
        return SIMD2(Float((point.x - bounds.midX) / bounds.height * 2), Float(y / bounds.height * 2))
    }

    // MARK: Keys

    package override func keyDown(with event: NSEvent) {
        guard event.modifierFlags.isDisjoint(with: [.command, .control, .option]), let characters = event.charactersIgnoringModifiers, press(characters, shift: event.modifierFlags.contains(.shift))
        else { return super.keyDown(with: event) }
    }

    /// What a key does here; false for one that does nothing.
    @discardableResult package func press(_ key: String, shift: Bool = false) -> Bool {
        guard let preview else { return false }
        if let view = ModelCamera.View.allCases.first(where: { $0.key == key }) {
            preview.look(from: view)
            return true
        }
        let step = bounds.height / 12
        func arrow(_ x: CGFloat, _ y: CGFloat) { shift ? pan(-x, -y) : orbit(x, y) }
        switch key.lowercased() {
        case "f": preview.fit()
        case "e": preview.showsEdges.toggle()
        case "w": preview.wireframe.toggle()
        case "g": preview.showsGrid.toggle()
        case "o": preview.toggleProjection()
        case "l" where preview.scene.parts.count > 1: preview.showsParts.toggle()
        case "+", "=": preview.zoom(1.25)
        case "-", "_": preview.zoom(0.8)
        case "\u{F702}": arrow(-step, 0)
        case "\u{F703}": arrow(step, 0)
        case "\u{F700}": arrow(0, -step)
        case "\u{F701}": arrow(0, step)
        default: return false
        }
        return true
    }
}

struct ModelCanvasView: NSViewRepresentable {
    let preview: ModelPreview
    let theme: ChromeTheme
    let name: String

    func makeNSView(context: Context) -> ModelCanvas {
        let canvas = ModelCanvas(device: preview.scene.gpu.device)
        canvas.show(preview, theme: theme, name: name)
        return canvas
    }

    func updateNSView(_ canvas: ModelCanvas, context: Context) { canvas.show(preview, theme: theme, name: name) }

    static func dismantleNSView(_ canvas: ModelCanvas, coordinator: ()) { canvas.letGo() }
}
