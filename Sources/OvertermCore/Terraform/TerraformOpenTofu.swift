import Foundation

/// Whether a root is OpenTofu's (TF-G8), and what that means for the runs
/// Overterm starts. `tofu` in a pane is read like `terraform` everywhere
/// (`TerraformCommandLine.tools`, the agent guard, the pane warnings), but
/// Overterm's own plan and init run `terraform`: in a root OpenTofu owns —
/// `.tofu` files terraform never reads, its registry in the lock file, a
/// pinned tofu — that plan would be of another configuration, and its init
/// would rewrite what tofu fetched. So they are refused there, said, until
/// a real tofu is supported. Pure.
package enum TerraformOpenTofu {
    /// What says a root is OpenTofu's, the first found.
    package enum Sign: Equatable, Sendable {
        /// A version pin for tofu: `.opentofu-version`, `.tool-versions`'
        /// `opentofu` line, `mise.toml`'s `opentofu` tool.
        case pin(file: String)
        /// `registry.opentofu.org` in `.terraform.lock.hcl`: tofu wrote it.
        case lockRegistry
        /// A `.tofu` or `.tofu.json` file: terraform never reads one.
        case tofuFiles

        /// Why, as the card says it.
        package var reason: String {
            switch self {
            case .pin(let file): file == ".opentofu-version" ? "pinned in .opentofu-version" : "tofu pinned in \(file)"
            case .lockRegistry: "registry.opentofu.org in its lock file"
            case .tofuFiles: "it has .tofu files, which terraform doesn't read"
            }
        }
    }

    /// The version files a tofu pin is looked for in, nearest first.
    package static let pinFiles = [".opentofu-version", ".tool-versions", "mise.toml"]

    /// Whether `text`, the file `name`, pins tofu.
    package static func pins(_ name: String, _ text: String) -> Bool {
        switch name {
        case ".opentofu-version":
            return TerraformVersionPins.terraformVersionFile(text) != nil
        case ".tool-versions":
            return text.split(whereSeparator: \.isNewline).contains { line in
                let words = line.split(separator: " ", omittingEmptySubsequences: true)
                return words.count >= 2 && words[0] == "opentofu"
            }
        case "mise.toml":
            var inTools = false
            for raw in text.split(whereSeparator: \.isNewline) {
                let line = raw.trimmingCharacters(in: .whitespaces)
                if line.hasPrefix("[") {
                    inTools = line == "[tools]"
                    continue
                }
                let key = line.split(separator: "=", maxSplits: 1).first?.trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                if inTools, line.contains("="), key == "opentofu" || key == "aqua:opentofu/opentofu" { return true }
            }
            return false
        default:
            return false
        }
    }

    /// Whether a file of the root's folder is OpenTofu's alone.
    package static func isTofuFile(_ name: String) -> Bool { name.hasSuffix(".tofu") || name.hasSuffix(".tofu.json") }

    /// The sign, from what was read: the pin file found (nil: none), the
    /// lock file's providers, the root's file names.
    package static func sign(pinFile: String?, lockProviders: [TerraformLockFile.Provider]?, fileNames: [String]) -> Sign? {
        if let pinFile { return .pin(file: pinFile) }
        if lockProviders?.contains(where: { $0.host == "registry.opentofu.org" }) == true { return .lockRegistry }
        if fileNames.contains(where: isTofuFile) { return .tofuFiles }
        return nil
    }

    /// Whether the binary Overterm runs is a tofu, by its name: the person
    /// set Settings ▸ Terraform ▸ terraform to one.
    package static func runsTofu(_ binary: String?) -> Bool {
        guard let binary, !binary.isEmpty else { return false }
        return (binary as NSString).lastPathComponent == "tofu"
    }

    /// Why Overterm's plan or init doesn't start in a root with `sign`
    /// when it would run `binary`, or nil.
    package static func refusal(_ sign: Sign?, binary: String?) -> String? {
        guard let sign, !runsTofu(binary) else { return nil }
        return "This is an OpenTofu root (\(sign.reason)): Overterm's plan and init run terraform, not tofu, so they don't start here — run tofu in a terminal in the root"
    }

    /// The card's line: what Overterm does with the root.
    package static func line(_ sign: Sign, binary: String?) -> String {
        if runsTofu(binary) {
            return "OpenTofu root (\(sign.reason)). Overterm runs tofu here, as Settings ▸ Terraform ▸ terraform says — untried with tofu."
        }
        return "OpenTofu root (\(sign.reason)). Overterm's runs use terraform, so Plan and Init are off here: run tofu in a terminal."
    }
}
