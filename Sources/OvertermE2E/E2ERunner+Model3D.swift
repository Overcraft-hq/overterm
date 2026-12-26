#if E2E
import AppKit
import OvertermModelKit
import simd

/// A 3D file opened in the editor: one of each format, drawn in its place —
/// framed, coloured, its parts to hide, its facts in a line — in a light and
/// a dark theme; written again under the camera; a damaged one a sentence;
/// nothing drawn while it is still, nothing held once its tab closes.
extension E2ERunner {
    private var canvas: ModelCanvas? { app.editor.flatMap { Self.canvas(in: $0.fileHost) } }

    private static func canvas(in view: NSView) -> ModelCanvas? {
        for child in view.subviews {
            if let found = child as? ModelCanvas ?? canvas(in: child) { return found }
        }
        return nil
    }

    private var solid: ModelPreview? {
        if case .model(let preview)? = app.editor?.active?.filePart?.phase { preview } else { nil }
    }

    /// A picture to look at, only when a folder is named for them.
    private func modelPicture(_ name: String) async {
        guard let folder = ProcessInfo.processInfo.environment["OVERTERM_E2E_READ_DIR"], !folder.isEmpty else { return }
        await pause(0.5)
        try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        app.captureWindow(to: "\(folder)/model3D-\(name).png")
    }

    /// The canvas's own pixels, out of the window's picture: how many of its
    /// middle's differ from its corner's ground.
    private func drawnShare() -> Double {
        share { at, ground in
            abs(at.redComponent - ground.redComponent) + abs(at.greenComponent - ground.greenComponent) + abs(at.blueComponent - ground.blueComponent) > 0.12
        }
    }

    /// How much of the middle is the pegs' base, green on top and blue at its
    /// sides where the pegs are red. Drawn again first: of a window behind
    /// others, the picture macOS gives can be the frame before.
    private func baseShare() -> Double {
        canvas?.needsDisplay = true
        return share { at, _ in max(at.greenComponent, at.blueComponent) - at.redComponent > 0.15 }
    }

    private func share(_ counts: (NSColor, NSColor) -> Bool) -> Double {
        guard let canvas, let image = app.windowImage(), window.frame.width > 0 else { return 0 }
        let rep = NSBitmapImageRep(cgImage: image)
        let scale = CGFloat(image.width) / window.frame.width
        let frame = canvas.convert(canvas.bounds, to: nil)
        func color(_ x: CGFloat, _ y: CGFloat) -> NSColor? {
            rep.colorAt(x: Int((frame.minX + frame.width * x) * scale), y: Int((window.frame.height - frame.minY - frame.height * y) * scale))
        }
        guard let ground = color(0.5, 0.985) else { return 0 }
        var differ = 0, all = 0
        for x in stride(from: 0.3, through: 0.7, by: 0.02) {
            for y in stride(from: 0.3, through: 0.7, by: 0.02) {
                guard let at = color(x, y) else { continue }
                all += 1
                if counts(at, ground) { differ += 1 }
            }
        }
        return all > 0 ? Double(differ) / Double(all) : 0
    }

    private func write(_ data: Data, to url: URL, later: Double) {
        try? data.write(to: url)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(later)], ofItemAtPath: url.path)
    }

    package func model3DScenario() async {
        let repo = scratch.appendingPathComponent("model-3d")
        try? FileManager.default.removeItem(at: repo)
        do { try ModelFixtures.write(to: repo) } catch { return check("the files are made", false, "\(error)") }
        try? await git(["init", "-q", "-b", "main"], in: repo)
        app.newTab(in: repo)
        _ = await eventually(8) { self.app.tree.root?.standardizedFileURL.path == repo.standardizedFileURL.path }
        Settings.shared.set("appearance.theme", .string("Claude Light"))
        check("a light theme", await eventually(5) { self.app.theme?.isDark == false })

        let all: [(name: String, summary: String, status: String, isText: Bool)] = [
            ("two-blocks.stl", "model stl 24 triangles 1 parts", "60 × 20 × 30 mm (STL says no unit: taken as mm) — 24 triangles — 2 separate bodies", false),
            ("bracket.stl", "model stl 12 triangles 1 parts", "40 × 25 × 10 mm", true),
            ("pegs.3mf", "model threeMF 36 triangles 3 parts", "60 × 40 × 28 mm — 36 triangles — 3 bodies", false),
            ("lamp.3mf", "model threeMF 24 triangles 2 parts", "30 × 30 × 15 mm", false),
            ("tag.3mf", "model threeMF 24 triangles 2 parts", "20 × 20 × 15 mm", false),
            ("housing.step", "model step 36 triangles 3 parts", "80 × 50 × 40 mm — 36 triangles — 3 bodies", true),
            ("surfaces.igs", "model iges 12 triangles", "30 × 20 × 10 mm", true),
            ("square.brep", "model brep 2 triangles 1 parts", "20 × 10 × 0 mm", true),
            ("tower.obj", "model obj 24 triangles 2 parts", "25 × 20 × 10 mm (OBJ says no unit", true),
            ("colours.ply", "model ply 12 triangles 1 parts", "30 × 30 × 30 mm (PLY says no unit", false),
            ("table.gltf", "model gltf 60 triangles 5 parts", "1.2 × 0.76 × 0.8 m — 60 triangles — 5 bodies", true),
            ("table.glb", "model glb 60 triangles 5 parts", "1.2 × 0.76 × 0.8 m", false),
            ("stand.usda", "model usd 24 triangles 2 parts", "40 × 30 × 20 cm — 24 triangles — 2 bodies", true),
            ("stand.usdz", "model usd 24 triangles 2 parts", "40 × 30 × 20 cm", false),
        ]
        for file in all {
            let url = repo.appendingPathComponent(file.name)
            app.openInEditor(url)
            guard let editor = app.editor else { return check("the editor exists", false) }
            if file.name == all[0].name { app.setEditorZoomed(true) }
            let read = await eventually(20) { editor.active?.url == url && editor.active?.filePart?.summary.hasPrefix(file.summary) == true }
            check("\(file.name) is read", read, editor.active?.filePart?.summary ?? "no preview")
            guard read else { continue }
            let status = editor.active?.filePart?.footer ?? ""
            check("\(file.name): its size, triangles and bodies said", status.hasPrefix(file.status), status)
            check("\(file.name): shown, not \"Binary file.\"", !editor.fileHost.isHidden && editor.unshownView.isHidden && editor.scrollView.isHidden)
            check("\(file.name): Open as Text \(file.isText ? "offered" : "not offered")", editor.header.previewAvailable == file.isText && (!file.isText || editor.header.previewKind == .model))
            check("\(file.name): drawn", await eventually(5) { (self.canvas?.frames ?? 0) > 0 })
            var share = 0.0
            _ = await eventually(5) {
                share = self.drawnShare()
                return share > 0.15
            }
            check("\(file.name): the part fills the middle of the view", share > 0.15, "\(share)")
            await modelPicture("light-\(file.name.replacingOccurrences(of: ".", with: "-"))")
        }
        await modelControls(repo)
        await modelRewrites(repo)
        await modelDark(repo)
        await modelLarge(repo)
        await modelLetGo(repo)
        app.setEditorZoomed(false)
        Settings.shared.set("appearance.theme", nil)
    }

    private func open(_ name: String, in repo: URL) async -> ModelPreview? {
        let url = repo.appendingPathComponent(name)
        app.openInEditor(url)
        _ = await eventually(20) { self.app.editor?.active?.url == url && self.solid != nil && self.canvas?.preview === self.solid }
        return solid
    }

    private func modelControls(_ repo: URL) async {
        guard let preview = await open("pegs.3mf", in: repo), let canvas else { return check("the 3MF is open", false) }
        check("it takes the keys", window.makeFirstResponder(canvas))
        check("three parts, their list beside it", preview.showsParts && preview.scene.parts.count == 3)
        // Still: nothing is drawn.
        await pause(1)
        let still = canvas.frames
        await pause(1.5)
        check("still, it draws nothing", canvas.frames == still, "\(canvas.frames - still) frames")
        let first = preview.viewpoint.camera
        canvas.press("1")
        check("1 looks from the front", preview.viewpoint.camera.standardView == .front)
        check("which draws it again", await eventually(3) { canvas.frames > still })
        await modelPicture("light-front")
        canvas.press("2")
        check("2 from the top", preview.viewpoint.camera.standardView == .top)
        await modelPicture("light-top")
        canvas.press("3")
        check("3 from the right", preview.viewpoint.camera.standardView == .right)
        canvas.press("0")
        check("0 from the corner again", preview.viewpoint.camera.standardView == .isometric)
        canvas.press("+")
        check("+ comes nearer", preview.viewpoint.camera.half < first.half)
        canvas.press("\u{F702}")
        check("an arrow turns it", preview.viewpoint.camera.standardView == nil)
        canvas.press("\u{F702}", shift: true)
        check("⇧ with one moves it", simd_length(preview.viewpoint.camera.target - first.target) > 0)
        canvas.press("0")
        canvas.press("f")
        check("F fits it again", abs(preview.viewpoint.camera.half - first.half) < first.half * 0.01, "\(preview.viewpoint.camera.half) \(first.half)")
        canvas.press("o")
        check("O makes it orthographic", preview.viewpoint.camera.isOrthographic)
        await modelPicture("light-orthographic")
        canvas.press("o")
        canvas.press("w")
        check("W shows its triangles' lines", preview.wireframe)
        await modelPicture("light-wireframe")
        canvas.press("w")
        canvas.press("e")
        check("E takes its edges away", !preview.showsEdges)
        canvas.press("e")
        check("the base is in the picture", await eventually(5) { self.baseShare() > 0.1 }, "\(baseShare()) of the view")
        preview.setPart(0, shown: false)
        check("a part hidden is out of the count", preview.status.contains("2 of 3 bodies shown"), preview.status)
        check("and out of the picture", await eventually(5) { self.baseShare() < 0.01 }, "\(baseShare()) of the view")
        await modelPicture("light-part-hidden")
        preview.hidden = []
        let spoken = canvas.accessibilityLabel() ?? ""
        check("VoiceOver hears what it is", spoken.contains("3D model pegs.3mf") && spoken.contains("60 by 40 by 28 millimeters") && spoken.contains("3 bodies"), spoken)

        // Its text, and back.
        guard let step = await open("housing.step", in: repo), let editor = app.editor else { return check("the STEP is open", false) }
        check("a STEP file's parts have their names", step.scene.parts.map(\.name) == ["Housing", "Lid", "Post"], "\(step.scene.parts.map(\.name))")
        editor.toggleMarkdownPreview()
        check("the eye shows its text", editor.fileHost.isHidden && !editor.scrollView.isHidden && editor.textView.string.hasPrefix("ISO-10303-21;"))
        editor.toggleMarkdownPreview()
        check("and the part again", !editor.fileHost.isHidden && editor.scrollView.isHidden)
    }

    private func modelRewrites(_ repo: URL) async {
        let url = repo.appendingPathComponent("live.stl")
        write(ModelFixtures.asciiSTL(ModelFixtures.triangles([([20, 20, 20], [0, 0, 0])])), to: url, later: -20)
        guard let preview = await open("live.stl", in: repo), let editor = app.editor, let canvas else { return check("the STL is open", false) }
        canvas.press("\u{F702}")
        canvas.press("+")
        let camera = preview.viewpoint.camera
        // A script writes it again, taller.
        write(ModelFixtures.asciiSTL(ModelFixtures.triangles([([20, 20, 35], [0, 0, 0])])), to: url, later: 5)
        editor.reloadIfChangedOnDisk()
        check("written again, it is read again", await eventually(10) { preview.status.hasPrefix("20 × 20 × 35 mm") }, preview.status)
        check("the same view of it", self.solid === preview && preview.viewpoint.camera == camera)
        // Half written: what showed stays, and says so.
        write(Data("solid live\n facet normal 0 0 0\n outer loop\n vertex 1 2".utf8), to: url, later: 10)
        editor.reloadIfChangedOnDisk()
        check("half written, the last one stays, said", await eventually(10) { preview.stale != nil } && self.solid === preview, preview.status)
        check("no offer to compare its lines over the picture", editor.inlineDiffBar.isHidden)
        await modelPicture("light-stale")
        write(ModelFixtures.binarySTL, to: url, later: 15)
        editor.reloadIfChangedOnDisk()
        check("whole again, it follows", await eventually(10) { preview.stale == nil && preview.status.hasPrefix("60 × 20 × 30 mm") }, preview.status)
        check("binary now: no text to open", editor.header.previewAvailable == false)

        let bad = repo.appendingPathComponent("damaged.step")
        write(Data("ISO-10303-21;\nnothing of the kind\n".utf8), to: bad, later: 0)
        app.openInEditor(bad)
        check(
            "a damaged file is a sentence", await eventually(20) { editor.active?.url == bad && editor.active?.filePart?.summary.hasPrefix("failed: ") == true },
            editor.active?.filePart?.summary ?? "")
        await modelPicture("light-damaged")
    }

    private func modelDark(_ repo: URL) async {
        Settings.shared.set("appearance.theme", .string("Claude Dark"))
        check("a dark theme", await eventually(5) { self.app.theme?.isDark == true })
        for name in ["housing.step", "pegs.3mf", "two-blocks.stl", "tower.obj", "colours.ply", "table.glb", "stand.usda"] {
            guard await open(name, in: repo) != nil else {
                check("\(name) opens in the dark", false)
                continue
            }
            var share = 0.0
            _ = await eventually(5) {
                share = self.drawnShare()
                return share > 0.15
            }
            check("\(name) reads on the dark ground", share > 0.15, "\(share)")
            await modelPicture("dark-\(name.replacingOccurrences(of: ".", with: "-"))")
        }
        if let canvas {
            canvas.press("w")
            await modelPicture("dark-wireframe")
            canvas.press("w")
        }
        app.setEditorZoomed(false)
        await pause(0.5)
        let beside = await open("housing.step", in: repo)
        beside?.look(from: .isometric)
        app.setEditorZoomed(true)
        await pause(0.5)
        app.setEditorZoomed(false)
        check(
            "made narrower, a fitted part is fitted again",
            await eventually(3) {
                guard let beside, let canvas = self.canvas, canvas.bounds.height > 0 else { return false }
                var fitted = beside.viewpoint.camera
                fitted.fit(beside.scene.standing(beside.scene.bounds), aspect: Float(canvas.bounds.width / canvas.bounds.height))
                return abs(fitted.half - beside.viewpoint.camera.half) < fitted.half * 0.01
            })
        await modelPicture("dark-column")
        app.setEditorZoomed(true)
    }

    /// A scan's worth: a million triangles opened, then turned.
    private func modelLarge(_ repo: URL) async {
        let url = repo.appendingPathComponent("scan.stl")
        write(ModelFixtures.largeSTL(triangles: 1_000_000), to: url, later: 0)
        let started = Date()
        app.openInEditor(url)
        let read = await eventually(60) { self.app.editor?.active?.url == url && (self.canvas?.frames ?? 0) > 0 && self.canvas?.preview === self.solid && self.solid != nil }
        let opened = Date().timeIntervalSince(started)
        guard read, let preview = solid, let canvas else { return check("a million triangles open", false) }
        await modelPicture("dark-scan")
        let first = canvas.frames
        let turning = Date()
        var slowest = 0.0, sum = 0.0
        for step in 0..<60 {
            preview.change { $0.orbit(6, step % 2 == 0 ? 1 : -1, height: 600) }
            let limit = Date().addingTimeInterval(2)
            while canvas.frames <= first + step, Date() < limit { await pause(0.001) }
            slowest = max(slowest, canvas.lastFrame)
            sum += canvas.lastFrame
        }
        let took = Date().timeIntervalSince(turning)
        print(
            String(
                format: "E2E model3D: %d triangles open in %.2f s; 60 turns in %.2f s, the GPU %.1f ms a frame, %.1f ms at most", preview.scene.triangles, opened, took, sum / 60 * 1000,
                slowest * 1000))
        check("a million triangles open in seconds", opened < 15, "\(opened) s")
        check("and turn smoothly", canvas.frames - first >= 60 && sum / 60 < 0.05, "\(canvas.frames - first) frames, \(sum / 60) s each")
    }

    private func modelLetGo(_ repo: URL) async {
        guard let editor = app.editor else { return }
        weak let scene = solid?.scene
        weak let preview = solid
        check("a scene is held while its tab is open", scene != nil)
        while !editor.buffers.isEmpty { editor.removeBuffer(at: editor.buffers.count - 1) }
        check("closed, nothing of it is kept", await eventually(10) { scene == nil && preview == nil })
    }
}
#endif
