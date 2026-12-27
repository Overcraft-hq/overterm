import AppKit
import Combine
import SwiftUI

/// A Terraform file in the editor (analysis 4.14, stage 1a): its module
/// folder's bar under the text — Validate, Format, what the last validate
/// said — `terraform fmt` on save where the checkout already passes
/// `fmt -check`, validate's diagnostics on the lines they name, and F12
/// and ⇧⌘O by the module's own index (`TerraformConfigIndex`) where
/// terraform-ls isn't running. Format is an edit (`replaceText`), undoable;
/// nothing is written behind the buffer, and nothing ever runs `init`.
extension EditorViewController {
    package func attachTerraform(_ buffer: EditorBuffer) {
        guard let url = buffer.url, buffer.document.unavailable == nil, buffer.sqlConsole == nil, TerraformEditorModel.isTerraform(url) else { return }
        let folder = TerraformEditorModel.shared.folder(for: url)
        buffer.terraform = folder
        folder.attach(buffer)
        TerraformEditorModel.shared.checkFormat(for: folder)
        applyTerraformTestDiagnostics(buffer)
        applyTerraformLintDiagnostics(buffer)
        TerraformCarriedProviders.shared.lookAgain(folder.checkout)
        // terraform-ls is told the terraform Overterm runs: the login shell's PATH, asked off the main thread.
        if Settings.shared.editorLanguageServers, LanguageServers.spec(for: url)?.id == "terraform" { TerraformCLI.warm() }
    }

    /// The bar under a Terraform file's text.
    package func showTerraformBar(_ folder: TerraformFolder) {
        // Which root this file is: read now, while the bar shows it (TF-U5).
        if let path = active?.url?.standardizedFileURL.path {
            let checkout = folder.checkout.standardizedFileURL.path
            let relative = path.hasPrefix(checkout + "/") ? String(path.dropFirst(checkout.count + 1)) : nil
            if let relative, folder.roots.changed != [relative] { folder.roots.read(changed: [relative], checkout: folder.checkout, head: nil) }
        }
        consoleHost.rootView = AnyView(
            TerraformEditorBar(
                folder: folder, model: TerraformEditorModel.shared, theme: chrome, title: terraformTitle(folder),
                validate: { [weak self] in self?.validateTerraform(manual: true) },
                format: { [weak self] in
                    guard let self, let buffer = self.active else { return }
                    _ = self.formatTerraform(buffer, manual: true, then: {})
                },
                askWhy: terraformHost == nil
                    ? nil
                    : { [weak self, weak folder] in
                        guard let folder else { return }
                        self?.terraformHost?.askWhy(validateOf: folder)
                    },
                plan: terraformHost == nil
                    ? nil
                    : { [weak self, weak folder] path in
                        guard let folder, let card = folder.roots.cards[path], let checkout = folder.roots.readCheckout else { return NSSound.beep() }
                        self?.terraformHost?.planFromEditor(card, checkout: checkout)
                    },
                lint: terraformHost == nil
                    ? nil
                    : { [weak self, weak folder] path in
                        guard let folder, let card = folder.roots.cards[path], let checkout = folder.roots.readCheckout else { return NSSound.beep() }
                        self?.terraformHost?.lintFromEditor(card, checkout: checkout)
                    },
                test: terraformHost == nil || !(active?.url.map { TerraformEditorTest.isTestFile($0) } ?? false)
                    ? nil
                    : { [weak self, weak folder] in
                        guard let self, let folder, let file = self.active?.url,
                            let (card, checkout, relative) = TerraformEditorTest.target(file, roots: folder.roots)
                        else { return NSSound.beep() }
                        self.terraformHost?.testFromEditor(card, checkout: checkout, file: relative)
                    },
                typeInTerminal: terraformHost == nil
                    ? nil
                    : { [weak self, weak folder] line in
                        guard let folder else { return }
                        self?.terraformHost?.typeInTerminal(line, in: folder.url)
                    },
                docs: { [weak self] in self?.showTerraformDocs() },
                openRegistry: terraformHost == nil ? nil : { [weak self] url in self?.terraformHost?.openTerraformDocsLink(url) }))
        consoleHeight.constant = TerraformEditorBar.height
    }

    /// The folder as the checkout names it: `envs/dev`.
    private func terraformTitle(_ folder: TerraformFolder) -> String {
        let checkout = folder.checkout.standardizedFileURL.path
        let path = folder.url.standardizedFileURL.path
        if path == checkout { return folder.url.lastPathComponent }
        return path.hasPrefix(checkout + "/") ? String(path.dropFirst(checkout.count + 1)) : path
    }

    // MARK: Validate

    /// Validates the showing file's folder (the bar's button, the palette).
    package func validateTerraform(manual: Bool) {
        guard let buffer = active, let folder = buffer.terraform else { return NSSound.beep() }
        // A manual run asks fmt -check again: the checkout may have been formatted since.
        if manual { TerraformEditorModel.shared.checkFormat(for: folder, again: true) }
        // Validate reads the files: what's on screen is saved first, as a
        // person would — and validated once it is written, which format on
        // save may make later than this returns (`terraformSaved`).
        if manual, buffer.document.isDirty {
            buffer.terraformValidatesOnSave = true
            return save(buffer, overwriting: false)
        }
        folder.validate(manual: manual, ask: manual ? askAboutProviders : nil)
    }

    private var askAboutProviders: @MainActor (TerraformCarried) async -> Bool {
        { [weak self] in await TerraformCarriedProviders.shared.ask($0, over: self?.view.window) }
    }

    /// After a save: validate where terraform-ls isn't running (it has its
    /// own), and always when the save was Validate's.
    package func terraformSaved(_ buffer: EditorBuffer) {
        guard let folder = buffer.terraform, let url = buffer.url else { return }
        if buffer.terraformValidatesOnSave {
            buffer.terraformValidatesOnSave = false
            return folder.validate(manual: true, ask: askAboutProviders)
        }
        guard LanguageServers.shared.existingServer(for: url) == nil else { return }
        folder.validate(manual: false)
    }

    package func observeTerraformDiagnostics() {
        // Delivered on the main queue: the editor is reached there only.
        nonisolated(unsafe) weak var editor = self
        NotificationCenter.default.addObserver(forName: .terraformDiagnostics, object: nil, queue: .main) { note in
            guard let folder = note.object as? TerraformFolder else { return }
            MainActor.assumeIsolated { editor?.receiveTerraform(folder) }
        }
    }

    private func receiveTerraform(_ folder: TerraformFolder) {
        // Only over the text validate read: a buffer edited since it started
        // keeps no marks (its edit dropped them); its next save validates again.
        for buffer in buffers where buffer.terraform === folder && folder.describes(buffer) {
            guard let url = buffer.url else { continue }
            let text = buffer.storage.string as NSString
            // Validate's marks replace validate's only: a test run's
            // (`terraformTestSource`) share the array and stay until the
            // next test run says otherwise.
            let tests = buffer.terraformDiagnostics.filter {
                $0.source == Self.terraformTestSource || Self.terraformLintSources.contains($0.source ?? "")
            }
            buffer.terraformDiagnostics =
                tests
                + folder.diagnostics(for: url).compactMap { diagnostic in
                    guard let start = diagnostic.start else { return nil }
                    return EditorDiagnostic(
                        range: TerraformValidation.range(from: start, to: diagnostic.end, in: text), severity: diagnostic.severity == .error ? .error : .warning,
                        message: diagnostic.message, source: "terraform validate")
                }
            if buffer === active {
                textView.diagnostics = buffer.diagnostics
                updateProblemLines()
                updateStatus()
            }
        }
    }

    package func dropTerraformDiagnostics(_ buffer: EditorBuffer) {
        buffer.terraformDiagnostics = []
        guard buffer === active else { return }
        textView.diagnostics = buffer.diagnostics
        updateProblemLines()
    }

    // MARK: Format

    /// `terraform fmt` over `buffer`'s text, applied as one edit; false
    /// when it isn't a Terraform file (the caller formats some other way).
    /// `done` runs whatever came of it.
    @discardableResult
    package func formatTerraform(_ buffer: EditorBuffer, manual: Bool = false, then done: @escaping () -> Void) -> Bool {
        guard let url = buffer.url, TerraformEditorModel.isFormattable(url) else { return false }
        // A manual Format asks fmt -check again, as Validate does.
        if manual, let folder = buffer.terraform { TerraformEditorModel.shared.checkFormat(for: folder, again: true) }
        let version = buffer.version
        let text = buffer.storage.string
        Task { [weak self, weak buffer] in
            let result = await TerraformEditorModel.shared.format(text, file: url)
            defer { done() }
            guard let self, let buffer else { return }
            switch result {
            case .formatted(let formatted):
                buffer.terraform?.formatNote = nil
                // Typed over meanwhile: the newer text wins, unformatted.
                guard buffer.version == version, formatted != text else { return }
                self.replaceText(of: buffer, with: formatted)
            case .failed(let why):
                buffer.terraform?.formatNote = "Not formatted: \(why)"
            case .noTerraform:
                buffer.terraform?.formatNote = "Not formatted: no terraform found"
            }
        }
        return true
    }

    // MARK: Definitions and symbols, without terraform-ls

    /// Docs (TF-N7): the argument reference of the `resource` or `data`
    /// block the caret is in, from the provider's own schema in the file's
    /// root — or, in a module, the first root that calls it
    /// (`TerraformSchemaDocs`, read only on this press).
    package func showTerraformDocs() {
        guard let buffer = active, let folder = buffer.terraform else { return NSSound.beep() }
        let popover = TerraformDocsPopover.shared
        guard let target = TerraformSchemaDocs.target(at: textView.selectedRange().location, in: buffer.storage.string) else {
            return popover.say("Put the caret in a resource or data block: Docs reads its type from the provider's schema.", folder: folder)
        }
        let roots = folder.roots
        let checkout = roots.readCheckout ?? folder.checkout
        let root = (roots.roots.first { !$0.why.hasPrefix("through ") } ?? roots.roots.first).flatMap { roots.cards[$0.path]?.folder } ?? folder.url
        popover.show(target.kind, target.type, folder: folder, root: root, checkout: checkout)
    }

    /// F12 on `var.x`, `local.x`, `module.y`, `data.t.n`, `t.n`: the
    /// module's index is read and parsed off the main thread
    /// (`TerraformConfigIndex.load`), then the jump is made if the caret
    /// hasn't moved meanwhile.
    package func terraformDefinition(at index: Int) {
        guard let buffer = active, let url = buffer.url else { return NSSound.beep() }
        let tfvars = url.pathExtension.lowercased() == "tfvars"
        guard let address = TerraformConfigIndex.reference(at: index, in: buffer.storage.string, tfvars: tfvars) else { return NSSound.beep() }
        let folder = url.standardizedFileURL.deletingLastPathComponent()
        let open = Dictionary(
            buffers.compactMap { buffer in buffer.url.map { ($0.standardizedFileURL.path, buffer.storage.string) } }, uniquingKeysWith: { first, _ in first })
        let version = buffer.version
        Task { [weak self, weak buffer] in
            let definition = await TerraformConfigIndex.loadDefinition(of: address, in: folder, open: open)
            guard let self, let buffer, self.active === buffer, buffer.version == version else { return }
            guard let definition else { return NSSound.beep() }
            let range = definition.nameRange
            self.show(definition.file, selecting: { range })
        }
    }

    /// ⇧⌘O's list and the breadcrumb: the file's blocks, its locals each.
    package func terraformSymbols(_ buffer: EditorBuffer) -> [EditorSymbol] {
        guard let url = buffer.url else { return [] }
        return TerraformConfigIndex.definitions(in: buffer.storage.string, file: url).map { definition in
            let name = definition.address.hasPrefix("tfvars.") ? String(definition.address.dropFirst("tfvars.".count)) : definition.address
            return EditorSymbol(name: name, kind: definition.kind, range: definition.range, selection: definition.nameRange, depth: 0)
        }
    }
}

/// The bar under a Terraform file: its folder, Validate, Format, and what
/// the last of them said.
package struct TerraformEditorBar: View {
    @ObservedObject package var folder: TerraformFolder
    @ObservedObject package var model: TerraformEditorModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    package let title: String
    package let validate: () -> Void
    package let format: () -> Void
    /// Ask Why on a failed validate: its diagnostics to the checkout's agent.
    package var askWhy: (() -> Void)? = nil
    /// Plan the root at this path (TF-U5); nil where nobody can plan.
    package var plan: ((String) -> Void)? = nil
    /// Lint the root at this path (TF-N2): its installed scanners, on a press.
    package var lint: ((String) -> Void)? = nil
    /// This test file's run alone (TF-G4); nil unless the file is a `.tftest.hcl`.
    package var test: (() -> Void)? = nil
    /// A terminal in the folder with a line typed (TF-U2): needs-init's.
    package var typeInTerminal: ((String) -> Void)? = nil
    /// Docs on the type of the block the caret is in (TF-N7).
    package var docs: (() -> Void)? = nil
    /// The type's registry page, opened as any link is.
    package var openRegistry: ((URL) -> Void)? = nil
    @ObservedObject var popover = TerraformDocsPopover.shared
    @ObservedObject var providers = TerraformCarriedProviders.shared

    package static let height: CGFloat = 33

    private var failed: Bool {
        if case .problems(let errors, _) = folder.state, errors > 0 { return true }
        return false
    }

    private var formatNote: String? {
        if let note = folder.formatNote { return note }
        guard Settings.shared.terraformFormatOnSave else { return nil }
        switch model.checkoutPassesFormat(folder) {
        case true?: return "Formatted on save"
        case false?: return "Not formatted on save: the checkout doesn't pass terraform fmt -check"
        case nil: return nil
        }
    }

    private var stateColor: Color {
        switch folder.state {
        case .problems(let errors, _) where errors > 0: Color(nsColor: .systemRed)
        case .needsInit, .carried, .noTerraform, .failed, .problems: Color(nsColor: .systemOrange)
        case .valid: Color(nsColor: .systemGreen)
        default: theme.dimText
        }
    }

    package var body: some View {
        HStack(spacing: 8) {
            Text(verbatim: "Terraform").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.dimText)
            Text(verbatim: title).font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text).lineLimit(1)
                .truncationMode(.middle)
            TerraformEditorRootChip(roots: folder.roots, theme: theme, plan: plan, lint: lint)
            Button("Validate") { validate() }
                .disabled(folder.isRunning)
                .help("terraform validate in this folder, with no credential in its environment — it starts the providers, never init")
                .fixedSize()
                .accessibilityIdentifier("terraform.editor.validate")
            if let test {
                Button("Test") { test() }
                    .help("terraform test of this file alone (-filter), asked as the panel's Test is")
                    .fixedSize()
                    .accessibilityIdentifier("terraform.editor.test")
            }
            Button("Format") { format() }
                .help(KeyHints.help("terraform fmt over this file, as one edit you can undo", command: "editor.format", keys: keys))
                .fixedSize()
                .accessibilityIdentifier("terraform.editor.format")
            if let docs {
                Button("Docs") { docs() }
                    .help("The arguments of the resource or data block the caret is in, from its provider's own schema — read on this press, only where the lock file lets the providers start")
                    .fixedSize()
                    .accessibilityIdentifier("terraform.editor.docs")
                    .popover(
                        isPresented: Binding(
                            get: { popover.state != nil && popover.folder === folder }, set: { shown in if !shown { popover.close() } }),
                        arrowEdge: .top
                    ) {
                        TerraformSchemaDocView(state: popover.state ?? .failed(""), theme: theme, openRegistry: openRegistry)
                    }
            }
            if !folder.state.text.isEmpty {
                Text(verbatim: folder.state.text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(stateColor).lineLimit(1)
                    .truncationMode(.tail).help(folder.state.text)
                    .accessibilityIdentifier("terraform.editor.state")
            }
            if folder.state != .carried, let held = providers.holds(folder.checkout) {
                Text(verbatim: "terraform-ls waits: Validate asks first").font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(Color(nsColor: .systemOrange)).lineLimit(1).truncationMode(.tail)
                    .help("It would start the providers \(held.said)" as String)
                    .accessibilityIdentifier("terraform.editor.held")
            }
            if case .needsInit = folder.state, let typeInTerminal {
                Button(TerraformTerminalLine.title(TerraformTerminalLine.initialize)) { typeInTerminal(TerraformTerminalLine.initialize) }
                    .help(TerraformTerminalLine.help)
                    .accessibilityIdentifier("terraform.editor.typeInit")
            }
            if failed, let askWhy {
                Button("Ask Why") { askWhy() }
                    .help("Hands validate's errors to the checkout's agent: what's wrong, and what would fix it — never init, plan or apply")
                    .fixedSize()
                    .accessibilityIdentifier("terraform.editor.askWhy")
            }
            Spacer(minLength: 0)
            if let note = formatNote {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText).lineLimit(1).truncationMode(.tail)
                    .help(note)
            }
        }
        .padding(.horizontal, 10)
        .frame(height: Self.height)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.strip)
    }
}

/// The bar's root (TF-U5): the file's own root — its class, workspace and
/// Plan — or, in a module, the roots that call it, Plan a menu of them.
/// Nothing until the read has come; nothing outside every root.
private struct TerraformEditorRootChip: View {
    @ObservedObject var roots: TerraformReviewModel
    @ObservedObject var theme: ChromeTheme
    let plan: ((String) -> Void)?
    let lint: ((String) -> Void)?

    var body: some View {
        let direct = roots.roots.filter { !$0.why.hasPrefix("through ") }
        if let root = direct.first {
            HStack(spacing: 5) {
                chip(root)
                if let workspace = roots.cards[root.path]?.workspace {
                    Text(verbatim: "@" + workspace).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText)
                }
                if let plan {
                    Button("Plan") { plan(root.path) }
                        .fixedSize()
                        .help("Plan \(root.name) — asked first where its class or its code asks" as String)
                        .accessibilityIdentifier("terraform.editor.plan")
                }
                if let lint {
                    Button("Lint") { lint(root.path) }
                        .fixedSize()
                        .help(TerraformLintSection.help)
                        .accessibilityIdentifier("terraform.editor.lint")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("terraform.editor.root")
        } else if !roots.roots.isEmpty, let plan {
            Menu("Plan a Caller") {
                ForEach(roots.roots) { root in
                    Button((root.isProduction ? "PRODUCTION · " : "") + root.name) { plan(root.path) }
                }
            }
            .fixedSize()
            .help("This folder is a module: the roots that call it")
            .accessibilityIdentifier("terraform.editor.callers")
        }
    }

    private func chip(_ root: TerraformReview.Root) -> some View {
        Text(verbatim: root.rootClass.title.uppercased())
            .font(.system(size: ChromeMetrics.text(9.5), weight: .bold))
            .foregroundStyle(root.rootClass == .local ? theme.dimText : Color.white)
            .padding(.horizontal, 5).frame(height: 16)
            .background(
                RoundedRectangle(cornerRadius: 4).fill(root.isProduction ? TerraformPanelView.production : root.rootClass == .local ? theme.selected : Color.orange)
            )
            .help("\(root.name): \(root.rootClass.title)" as String)
            .accessibilityIdentifier("terraform.editor.class")
    }
}

/// Test from a test file's bar (TF-G4): the file's root, and the file as
/// `-filter=` names it — relative to the root. Pure but for the roots read.
@MainActor
package enum TerraformEditorTest {
    package static func isTestFile(_ url: URL) -> Bool {
        let name = url.lastPathComponent
        return name.hasSuffix(".tftest.hcl") || name.hasSuffix(".tftest.json")
    }

    package static func target(_ file: URL, roots: TerraformReviewModel) -> (TerraformRootCard, URL, String)? {
        guard let checkout = roots.readCheckout else { return nil }
        let path = file.standardizedFileURL.path
        // The nearest root above the file: the longest path that holds it.
        let held = roots.cards.values.filter { card in path.hasPrefix(card.folder.standardizedFileURL.path + "/") }
        guard let card = held.max(by: { $0.folder.path.count < $1.folder.path.count }) else { return nil }
        let relative = String(path.dropFirst(card.folder.standardizedFileURL.path.count + 1))
        return TerraformCommands.isTestFile(relative) ? (card, checkout, relative) : nil
    }
}
