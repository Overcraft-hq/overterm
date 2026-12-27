import Foundation

/// Resources made outside Terraform, brought in with `import` blocks
/// (TF-N5, D-11: state changes only through blocks, planned and applied).
/// `terraform query -json` (Terraform 1.14+) runs a root's `list` blocks
/// (its `.tfquery.hcl` files) and prints one `list_resource_found` line a
/// resource; with `-generate-config-out` and `-json` the generated resource
/// block rides on that line instead of going to a file. This reads those
/// lines through an allow-list — the list's address, the type, the display
/// name, the identity's plain values, the generated block — and drops
/// `resource_object` (every attribute, unmasked) as it is read. The
/// generated block is masked before it is kept: an attribute whose name is
/// a secret's, or whose line holds what `scrub` would hide, is written as
/// `null` with a comment, for the person to set.
///
/// From the ticked results it makes the HCL: an `import { to, identity }`
/// and its resource block for each, under names none of the root's
/// definitions has, put into the root's `imports.tf` — only on the
/// person's press, as one undoable editor edit, never by an agent. Saved,
/// a plan shows them as imports. Pure.
package enum TerraformImportBlocks {
    /// One resource a `list` block found.
    package struct Found: Equatable, Sendable, Identifiable {
        /// The list block's address: `list.aws_instance.all`.
        package var list: String
        /// The resource type it would be imported as.
        package var type: String
        /// What the provider calls it, scrubbed.
        package var displayName: String
        /// The identity, by attribute: only strings, numbers and bools are
        /// written; anything else makes it unwritable (`refusal`).
        package var identity: [String: TerraformValue]
        /// The name the generated block gave it, when it is a plain one.
        package var suggestedName: String?
        /// The generated resource block, masked; nil when none came.
        package var config: String?
        /// The attributes the mask set to null, sorted.
        package var masked: [String]
        /// Why it can't be written, or nil.
        package var refusal: String?

        /// The type and the identity's values: one resource, whichever list found it.
        package var id: String {
            type + "\u{0}" + identity.keys.sorted().map { $0 + "=" + (identity[$0].map(TerraformImportBlocks.said) ?? "") }.joined(separator: "\u{0}")
        }

        /// `id = i-0abc, region = eu-west-1`: the row's second line.
        package var identityLine: String {
            identity.keys.sorted().map { "\($0) = \(identity[$0].map(TerraformImportBlocks.said) ?? "")" }.joined(separator: ", ")
        }
    }

    /// The query stream's own lines.
    package enum Message: Equatable, Sendable {
        /// `list_start`: a list block began.
        case start(list: String, type: String)
        case found(Found)
        /// `list_complete`: a list block ended, with how many it found.
        case complete(list: String, type: String, total: Int)

        /// The raw log's line.
        package var logLine: String {
            switch self {
            case .start(let list, _): "\(list): listing…"
            case .found(let found): "\(found.list): found \(found.type) \(found.displayName)"
            case .complete(let list, _, let total): "\(list): \(total) found"
            }
        }
    }

    /// The message types this reads.
    package static let types: Set<String> = ["list_start", "list_resource_found", "list_complete"]

    /// A query line, `object` the whole JSON line; nil for any other type.
    package static func decode(type: String, object: [String: Any], scrub: (String) -> String) -> Message? {
        guard types.contains(type) else { return nil }
        let body = object[type] as? [String: Any] ?? [:]
        let list = scrub(String((body["address"] as? String ?? "?").prefix(512)))
        let resourceType = scrub(String((body["resource_type"] as? String ?? "?").prefix(256)))
        switch type {
        case "list_start":
            return .start(list: list, type: resourceType)
        case "list_complete":
            return .complete(list: list, type: resourceType, total: (body["total"] as? NSNumber)?.intValue ?? 0)
        default:
            return .found(found(body, list: list, type: resourceType, scrub: scrub))
        }
    }

    private static func found(_ body: [String: Any], list: String, type: String, scrub: (String) -> String) -> Found {
        var refusal: String?
        if !isIdentifier(type) { refusal = "its type isn't a plain name" }
        var identity: [String: TerraformValue] = [:]
        let raw = body["identity"] as? [String: Any] ?? [:]
        for (name, value) in raw.prefix(32) {
            let key = scrub(String(name.prefix(128)))
            guard isIdentifier(key) else {
                refusal = refusal ?? "an identity attribute's name isn't a plain one"
                continue
            }
            switch value {
            case let number as NSNumber where CFGetTypeID(number) == CFBooleanGetTypeID():
                identity[key] = .bool(number.boolValue)
            case let number as NSNumber:
                identity[key] = .number(number.stringValue)
            case let string as String:
                let cut = String(string.prefix(1_024))
                let scrubbed = scrub(cut)
                identity[key] = .string(scrubbed)
                // Written as it is or not at all: a value the scrub hides is never put in a file.
                if scrubbed != cut || string.count > 1_024 { refusal = refusal ?? "its identity holds what looks like a secret" }
                if quoted(cut) == nil { refusal = refusal ?? "its identity holds characters an HCL string can't" }
            case is NSNull:
                continue
            default:
                identity[key] = .unknown
                refusal = refusal ?? "its identity isn't plain values"
            }
        }
        if identity.isEmpty { refusal = refusal ?? "no identity came with it" }
        var config: String?
        var masked: [String] = []
        var suggested: String?
        if let generated = body["config"] as? String, !generated.isEmpty, generated.utf8.count <= 256 << 10 {
            let made = mask(generated, scrub: scrub)
            if let header = header(of: made.text), header.type == type {
                config = made.text
                masked = made.masked
                suggested = header.name
            }
        }
        return Found(
            list: list, type: type, displayName: scrub(String((body["display_name"] as? String ?? "").prefix(256))), identity: identity,
            suggestedName: suggested, config: config, masked: masked, refusal: refusal)
    }

    // MARK: The generated block, masked

    /// The comment a masked attribute's `null` carries.
    package static let maskedNote = "# sensitive: left out by Overterm — set it before you plan"

    /// `hcl` with every attribute whose name is a secret's
    /// (`TerraformSecretNames.forAgents`) or whose line `scrub` changes
    /// set to `null` with `maskedNote` — a value over several lines
    /// (heredoc, object, list) dropped whole — and any other line `scrub`
    /// changes scrubbed. The masked names, sorted and unique.
    package static func mask(_ hcl: String, scrub: (String) -> String) -> (text: String, masked: [String]) {
        var out: [String] = []
        var masked: Set<String> = []
        var lines = hcl.components(separatedBy: "\n")[...]
        while let line = lines.popFirst() {
            guard let parsed = attribute(line) else {
                out.append(scrub(line))
                continue
            }
            let (indent, name, value) = parsed
            let secret = TerraformSecretNames.forAgents(name)
            // The value's lines: a heredoc to its marker, brackets to their close.
            var rest: [String] = []
            if let marker = heredocMarker(value) {
                while let next = lines.popFirst() {
                    rest.append(next)
                    if next.trimmingCharacters(in: .whitespaces) == marker { break }
                }
            } else {
                var depth = bracketDepth(value)
                while depth > 0, let next = lines.popFirst() {
                    rest.append(next)
                    depth += bracketDepth(next)
                }
            }
            let whole = ([line] + rest)
            if secret || whole.contains(where: { scrub($0) != $0 }) {
                masked.insert(name)
                out.append("\(indent)\(name) = null \(maskedNote)")
            } else {
                out.append(contentsOf: whole)
            }
        }
        return (out.joined(separator: "\n"), masked.sorted())
    }

    /// `  name = value` → its indentation, name and value.
    private static func attribute(_ line: String) -> (String, String, String)? {
        let indent = String(line.prefix { $0 == " " || $0 == "\t" })
        let rest = line.dropFirst(indent.count)
        let name = rest.prefix { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == "-") }
        guard !name.isEmpty, let first = name.first, first.isLetter || first == "_" else { return nil }
        let after = rest.dropFirst(name.count).drop { $0 == " " || $0 == "\t" }
        guard after.hasPrefix("="), !after.hasPrefix("==") else { return nil }
        return (indent, String(name), String(after.dropFirst()).trimmingCharacters(in: .whitespaces))
    }

    private static func heredocMarker(_ value: String) -> String? {
        guard value.hasPrefix("<<") else { return nil }
        let marker = value.dropFirst(2).drop { $0 == "-" || $0 == "~" }.prefix { $0.isLetter || $0.isNumber || $0 == "_" }
        return marker.isEmpty ? nil : String(marker)
    }

    /// Opening minus closing brackets outside strings.
    private static func bracketDepth(_ text: String) -> Int {
        var depth = 0
        var inString = false
        var escaped = false
        for character in text {
            if inString {
                if escaped {
                    escaped = false
                } else if character == "\\" {
                    escaped = true
                } else if character == "\"" {
                    inString = false
                }
                continue
            }
            switch character {
            case "\"": inString = true
            case "{", "[", "(": depth += 1
            case "}", "]", ")": depth -= 1
            case "#": return depth
            default: break
            }
        }
        return depth
    }

    /// A generated block's `resource "type" "name" {` line.
    package static func header(of config: String) -> (type: String, name: String)? {
        guard let first = config.split(separator: "\n", omittingEmptySubsequences: true).first else { return nil }
        let words = first.split(separator: " ")
        guard words.count == 4, words[0] == "resource", words[3] == "{" else { return nil }
        func label(_ word: Substring) -> String? {
            guard word.count >= 3, word.hasPrefix("\""), word.hasSuffix("\"") else { return nil }
            let inner = String(word.dropFirst().dropLast())
            return isIdentifier(inner) ? inner : nil
        }
        guard let type = label(words[1]), let name = label(words[2]) else { return nil }
        return (type, name)
    }

    // MARK: The blocks

    /// The names `found` are written under, by `Found.id`: the generated
    /// block's when it has one, else the display name's letters, else the
    /// list's name; a number after any name `taken` (the root's
    /// definitions, `type.name`) or given already has.
    package static func addresses(_ found: [Found], taken: Set<String>) -> [String: String] {
        var used = taken
        var addresses: [String: String] = [:]
        for item in found where item.refusal == nil && addresses[item.id] == nil {
            let base = item.suggestedName ?? name(from: item.displayName) ?? name(from: item.list.split(separator: ".").last.map(String.init) ?? "") ?? "imported"
            var candidate = item.type + "." + base
            var number = 2
            while used.contains(candidate) {
                candidate = item.type + "." + base + "_\(number)"
                number += 1
            }
            used.insert(candidate)
            addresses[item.id] = candidate
        }
        return addresses
    }

    /// A display name as a resource name: lowercased, runs of anything
    /// but letters and digits one `_`, a letter first, at most 60.
    package static func name(from text: String) -> String? {
        var name = ""
        for scalar in text.lowercased().unicodeScalars {
            if scalar.isASCII, CharacterSet.alphanumerics.contains(scalar) {
                name.unicodeScalars.append(scalar)
            } else if !name.isEmpty, !name.hasSuffix("_") {
                name += "_"
            }
        }
        while name.hasSuffix("_") { name.removeLast() }
        guard !name.isEmpty else { return nil }
        if let first = name.first, !first.isLetter { name = "r_" + name }
        return String(name.prefix(60))
    }

    /// `import { to = … identity = { … } }`.
    package static func importBlock(_ found: Found, address: String) -> String? {
        guard found.refusal == nil, !found.identity.isEmpty else { return nil }
        let keys = found.identity.keys.sorted()
        let width = keys.map(\.count).max() ?? 0
        var lines: [String] = []
        for key in keys {
            guard let value = found.identity[key], let written = hcl(value) else { return nil }
            lines.append("    " + key.padding(toLength: width, withPad: " ", startingAt: 0) + " = " + written)
        }
        return "import {\n  to = \(address)\n  identity = {\n" + lines.joined(separator: "\n") + "\n  }\n}\n"
    }

    /// The generated block under `address`'s name; or, with none, a
    /// comment that the block is still to write.
    package static func resourceBlock(_ found: Found, address: String) -> String {
        let name = address.split(separator: ".", maxSplits: 1).last.map(String.init) ?? address
        var lines = found.config?.components(separatedBy: "\n") ?? []
        guard let index = lines.firstIndex(where: { !$0.trimmingCharacters(in: .whitespaces).isEmpty }) else {
            return "# resource \"\(found.type)\" \"\(name)\" { … }: no block came with it — write it, or plan with -generate-config-out in a terminal.\n"
        }
        lines[index] = "resource \"\(found.type)\" \"\(name)\" {"
        var text = lines[index...].joined(separator: "\n")
        while text.hasSuffix("\n\n") { text.removeLast() }
        if !text.hasSuffix("\n") { text += "\n" }
        return text
    }

    /// The text written for `found` (those writable, in order), and the
    /// address each went under.
    package static func text(_ found: [Found], taken: Set<String>) -> (text: String, addresses: [String: String]) {
        let addresses = addresses(found, taken: taken)
        var parts: [String] = []
        var seen: Set<String> = []
        for item in found {
            guard let address = addresses[item.id], seen.insert(item.id).inserted, let block = importBlock(item, address: address) else { continue }
            var part = "# \(commentLine(item.list)): \(commentLine(item.displayName))\n" + block + "\n" + resourceBlock(item, address: address)
            if !item.masked.isEmpty { part = "# Left out, set before planning: \(item.masked.joined(separator: ", "))\n" + part }
            parts.append(part)
        }
        return (parts.joined(separator: "\n"), addresses)
    }

    /// Where the blocks go: the root's `imports.tf` — at its end when it
    /// exists, else a new one (the caller makes it empty, then edits it).
    package static let fileName = "imports.tf"

    package static func insertion(root: String, text: String, fileExists: Bool) -> TerraformMovedBlocks.Insertion {
        let file = root.isEmpty ? fileName : root + "/" + fileName
        let head = "# From terraform query (Overterm): saved, a plan shows these as imports.\n"
        return TerraformMovedBlocks.Insertion(file: file, line: nil, text: (fileExists ? "\n" : "") + head + "\n" + text)
    }

    // MARK: Already managed

    /// The results the root's state already has, by `Found.id`: a managed
    /// resource of the same type whose `id` is the identity's `id`. Only
    /// what the state says; nil-state says nothing.
    package static func managed(_ found: [Found], state: TerraformState?) -> [String: String] {
        guard let state else { return [:] }
        var byID: [String: String] = [:]
        for resource in state.resources where resource.mode == "managed" {
            guard case .object(let values) = resource.values, case .string(let id) = values["id"], !id.isEmpty else { continue }
            let key = resource.type + "\u{0}" + id
            if byID[key] == nil { byID[key] = resource.address }
        }
        var managed: [String: String] = [:]
        for item in found {
            guard case .string(let id) = item.identity["id"], let address = byID[item.type + "\u{0}" + id] else { continue }
            managed[item.id] = address
        }
        return managed
    }

    // MARK: HCL

    /// A value as HCL: a quoted string (escaped, templates doubled), a
    /// number, a bool; nil for anything else.
    package static func hcl(_ value: TerraformValue) -> String? {
        switch value {
        case .string(let text): return quoted(text)
        case .number(let number): return number.allSatisfy({ $0.isNumber || $0 == "." || $0 == "-" || $0 == "e" || $0 == "E" || $0 == "+" }) ? number : nil
        case .bool(let flag): return flag ? "true" : "false"
        default: return nil
        }
    }

    /// `text` as an HCL string: `\` and `"` escaped, `${` and `%{`
    /// doubled; nil when it holds a control character or is too long.
    package static func quoted(_ text: String) -> String? {
        guard text.count <= 1_024, !text.unicodeScalars.contains(where: { $0.properties.generalCategory == .control || $0.properties.generalCategory == .format })
        else { return nil }
        let escaped = text.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal)
            .replacingOccurrences(of: "${", with: "$${").replacingOccurrences(of: "%{", with: "%%{")
        return "\"" + escaped + "\""
    }

    package static func isIdentifier(_ text: String) -> Bool {
        guard (1...128).contains(text.count), let first = text.first, first.isASCII, first.isLetter || first == "_" else { return false }
        return text.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == "-") }
    }

    static func said(_ value: TerraformValue) -> String {
        switch value {
        case .string(let text): text
        case .number(let number): number
        case .bool(let flag): flag ? "true" : "false"
        default: "?"
        }
    }

    /// A line for a comment: no newline, at most 120.
    private static func commentLine(_ text: String) -> String {
        String(text.map { $0.isNewline ? " " : $0 }.prefix(120))
    }
}
