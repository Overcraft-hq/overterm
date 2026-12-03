import AppKit
import SwiftUI

/// The editor bar's Docs (TF-N7): what the press is showing, for the one
/// bar it was pressed in.
@MainActor
package final class TerraformDocsPopover: ObservableObject {
    package static let shared = TerraformDocsPopover()

    package enum State: Equatable {
        case reading(String)
        case shown(TerraformSchemaDocs.Answer)
        case failed(String)
    }

    @Published package private(set) var state: State?
    /// The folder whose bar shows it.
    package private(set) weak var folder: TerraformFolder?
    private var ticket = 0

    /// Docs for the type the caret is in, in `folder`'s root.
    package func show(_ kind: TerraformSchemaDoc.Kind, _ type: String, folder: TerraformFolder, root: URL, checkout: URL) {
        ticket += 1
        let mine = ticket
        self.folder = folder
        state = .reading(type)
        Task {
            let result = await TerraformSchemaDocs.shared.doc(kind, type, root: root, checkout: checkout)
            guard mine == ticket else { return }
            switch result {
            case .success(let answer): state = .shown(answer)
            case .failure(let failure): state = .failed(failure.description)
            }
        }
    }

    package func say(_ text: String, folder: TerraformFolder) {
        ticket += 1
        self.folder = folder
        state = .failed(text)
    }

    package func close() {
        ticket += 1
        state = nil
        folder = nil
    }
}

/// A type's argument reference, as its provider's schema says it: the
/// arguments (required first), the nested blocks, what is only read back.
package struct TerraformSchemaDocView: View {
    let state: TerraformDocsPopover.State
    @ObservedObject var theme: ChromeTheme
    /// The registry's page, opened as other links are; nil where none opens it.
    let openRegistry: ((URL) -> Void)?

    package var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            switch state {
            case .reading(let type):
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(verbatim: "Reading \(type) from its provider's schema…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                }
            case .failed(let text):
                Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).fixedSize(horizontal: false, vertical: true)
            case .shown(let answer):
                shown(answer)
            }
        }
        .padding(12)
        .frame(width: 480, alignment: .leading)
        .frame(maxHeight: 520)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.docs")
    }

    @ViewBuilder
    private func shown(_ answer: TerraformSchemaDocs.Answer) -> some View {
        let doc = answer.doc
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(verbatim: doc.type).font(.system(size: ChromeMetrics.text(13), weight: .semibold, design: .monospaced)).foregroundStyle(theme.text)
            Text(verbatim: doc.kind.title + (doc.deprecated ? " · deprecated" : "")).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            Spacer(minLength: 0)
            if let url = answer.registryURL, let openRegistry {
                Button("Registry") { openRegistry(url) }
                    .controlSize(.small)
                    .help("Opens \(url.absoluteString), where links open (Settings ▸ Browser)" as String)
                    .accessibilityIdentifier("terraform.docs.registry")
            }
        }
        Text(verbatim: TerraformSchemaDocText.source(answer)).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.dimText)
        ScrollView {
            VStack(alignment: .leading, spacing: 6) {
                if !doc.description.isEmpty {
                    Text(verbatim: doc.description).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text)
                        .fixedSize(horizontal: false, vertical: true)
                }
                section("Arguments", TerraformSchemaDocText.settable(doc.arguments), depth: 0)
                ForEach(Array(doc.blocks.enumerated()), id: \.offset) { _, block in blockView(block, depth: 0) }
                section("Attributes", doc.arguments.filter(\.isAttributeOnly), depth: 0)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
        }
    }

    @ViewBuilder
    private func section(_ title: String, _ arguments: [TerraformSchemaDoc.Argument], depth: Int) -> some View {
        if !arguments.isEmpty {
            if depth == 0 {
                Text(verbatim: title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.dimText).padding(.top, 4)
            }
            ForEach(Array(arguments.enumerated()), id: \.offset) { _, argument in
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        Text(verbatim: argument.name).font(.system(size: ChromeMetrics.text(11.5), weight: .medium, design: .monospaced)).foregroundStyle(theme.text)
                        Text(verbatim: argument.type).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.dimText).lineLimit(1)
                        Text(verbatim: TerraformSchemaDocText.flags(argument)).font(.system(size: ChromeMetrics.text(10.5)))
                            .foregroundStyle(argument.required ? Color.orange : theme.dimText)
                    }
                    if !argument.description.isEmpty {
                        Text(verbatim: argument.description).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(.leading, CGFloat(depth) * 14)
            }
        }
    }

    private func blockView(_ block: TerraformSchemaDoc.Block, depth: Int) -> AnyView {
        AnyView(
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(verbatim: block.name + " { }").font(.system(size: ChromeMetrics.text(11.5), weight: .medium, design: .monospaced)).foregroundStyle(theme.text)
                    Text(verbatim: TerraformSchemaDocText.blockFlags(block)).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.dimText)
                }
                if !block.description.isEmpty {
                    Text(verbatim: block.description).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                        .fixedSize(horizontal: false, vertical: true)
                }
                section("", TerraformSchemaDocText.settable(block.arguments), depth: 1)
                ForEach(Array(block.blocks.enumerated()), id: \.offset) { _, inner in blockView(inner, depth: depth + 1) }
            }
            .padding(.leading, CGFloat(depth) * 14)
            .padding(.top, 2))
    }
}

/// The words of the docs: what the view shows and the tests read. Pure.
package enum TerraformSchemaDocText {
    /// What may be set, required first, by name.
    package static func settable(_ arguments: [TerraformSchemaDoc.Argument]) -> [TerraformSchemaDoc.Argument] {
        arguments.filter { !$0.isAttributeOnly }.sorted { $0.required != $1.required ? $0.required : $0.name < $1.name }
    }

    package static func flags(_ argument: TerraformSchemaDoc.Argument) -> String {
        var words: [String] = []
        if argument.required { words.append("required") } else if argument.optional { words.append("optional") }
        if argument.computed, !argument.isAttributeOnly { words.append("computed") }
        if argument.sensitive { words.append("sensitive") }
        if argument.deprecated { words.append("deprecated") }
        return words.joined(separator: " · ")
    }

    package static func blockFlags(_ block: TerraformSchemaDoc.Block) -> String {
        var words = [block.nesting]
        if block.minItems > 0 { words.append("required") }
        if block.maxItems == 1 { words.append("at most one") } else if block.maxItems > 1 { words.append("at most \(block.maxItems)") }
        return words.joined(separator: " · ")
    }

    /// `hashicorp/aws 5.80.0 · from the installed provider's schema`.
    package static func source(_ answer: TerraformSchemaDocs.Answer) -> String {
        let parts = answer.doc.provider.split(separator: "/")
        let name = parts.count == 3 ? parts.dropFirst().joined(separator: "/") : answer.doc.provider
        return name + (answer.version.map { " \($0)" } ?? "") + " · from the installed provider's schema"
    }
}
