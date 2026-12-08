import Foundation

/// What `overterm` prints (pure): the usage, the tool list with each
/// tool's hints, a tool's help from its own schema, and a call's answer.
package enum CLIText {
    package static let usage = """
        overterm — this pane's Overterm tools, from a shell or a script

        Usage:
          overterm tools [--json]                      the tools this pane has, with their hints
          overterm help <tool>                         a tool's description and arguments
          overterm call <tool> [key=value …]           call a tool; prints its text
          overterm call <tool> --json '{"key": …}'     the arguments as one JSON object
          overterm call <tool> --json - < args.json    …read from standard input
          overterm call <tool> … --json                print the answer as JSON

          key=value is typed as the tool's schema says (a number, true/false,
          a,b,c for a list); key:=<json> passes JSON as it is.

        Shortcuts:
          overterm note search <words…>                notes_search
          overterm note read <note>                    notes_read
          overterm browser open <url>                  browser_navigate
          overterm browser snapshot                    browser_snapshot

        It runs in Overterm's panes only, through the pane's own bridge and
        token, so every call is the pane's: the same settings, the same asks
        before a write, the same refusals.

        Exit status: 0 done; 1 the tool refused, failed or was declined (its
        sentence on standard error); 2 a wrong call, or not in an Overterm
        pane; 3 Overterm didn't answer.
        """

    /// A tool's hints, as `tools` and `help` say them.
    package static func hints(_ tool: [String: Any]) -> String {
        let annotations = tool["annotations"] as? [String: Any] ?? [:]
        let readOnly = annotations["readOnlyHint"] as? Bool ?? false
        let destructive = annotations["destructiveHint"] as? Bool ?? true
        let outside = annotations["openWorldHint"] as? Bool ?? true
        var words = readOnly ? "read-only" : destructive ? "destructive" : "writes"
        if outside { words += ", outside" }
        return words
    }

    /// One line a tool: its name, its hints, its description's first sentence.
    package static func tools(_ tools: [[String: Any]]) -> String {
        guard !tools.isEmpty else { return "This pane has no tools now: Settings gives agents none." }
        let rows = tools.map { tool in (tool["name"] as? String ?? "?", "[" + hints(tool) + "]", summary(tool["description"] as? String ?? "")) }
        let nameWidth = min(rows.map(\.0.count).max() ?? 0, 28)
        let hintWidth = rows.map(\.1.count).max() ?? 0
        return rows.map { name, hint, text in
            pad(name, nameWidth) + "  " + pad(hint, hintWidth) + "  " + text
        }.joined(separator: "\n")
    }

    /// A description's first sentence, cut to a line.
    static func summary(_ text: String) -> String {
        let line = text.split(separator: "\n").first.map(String.init) ?? ""
        var sentence = line
        if let end = line.range(of: ". ") { sentence = String(line[..<end.lowerBound]) + "." }
        return sentence.count > 100 ? String(sentence.prefix(99)) + "…" : sentence
    }

    private static func pad(_ text: String, _ width: Int) -> String {
        text.count >= width ? text : text + String(repeating: " ", count: width - text.count)
    }

    /// `help <tool>`: everything its schema says.
    package static func help(_ tool: [String: Any]) -> String {
        let name = tool["name"] as? String ?? "?"
        var lines = ["\(name)  [\(hints(tool))]", ""]
        if let description = tool["description"] as? String { lines.append(description) }
        let schema = tool["inputSchema"] as? [String: Any] ?? [:]
        let properties = schema["properties"] as? [String: Any] ?? [:]
        let required = Set(schema["required"] as? [String] ?? [])
        lines.append("")
        if properties.isEmpty {
            lines.append("No arguments.")
            lines.append("")
            lines.append("  overterm call \(name)")
        } else {
            lines.append("Arguments:")
            // Required first, then by name.
            let keys = properties.keys.sorted { (required.contains($0) ? 0 : 1, $0) < (required.contains($1) ? 0 : 1, $1) }
            for key in keys {
                let property = properties[key] as? [String: Any] ?? [:]
                var kind = typeName(property)
                if required.contains(key) { kind += ", required" }
                var line = "  \(key) (\(kind))"
                if let description = property["description"] as? String, !description.isEmpty { line += " — " + description }
                if let choices = property["enum"] as? [Any], !choices.isEmpty { line += " One of: " + choices.map { "\($0)" }.joined(separator: ", ") + "." }
                lines.append(line)
            }
            let example = keys.filter(required.contains).map { "\($0)=…" }
            lines.append("")
            lines.append("  overterm call \(name)" + (example.isEmpty ? "" : " " + example.joined(separator: " ")))
        }
        return lines.joined(separator: "\n")
    }

    private static func typeName(_ property: [String: Any]) -> String {
        let types = (property["type"] as? String).map { [$0] } ?? property["type"] as? [String] ?? ["any"]
        var words = types.joined(separator: " or ")
        if types.contains("array"), let item = (property["items"] as? [String: Any])?["type"] as? String { words += " of \(item)" }
        return words
    }

    /// A call's answer as text: each part's text, an image said and not
    /// printed, anything else as JSON. `isError`: the tool's own refusal.
    package static func result(_ result: [String: Any]) -> (text: String, isError: Bool) {
        let isError = result["isError"] as? Bool ?? false
        var parts: [String] = []
        for item in result["content"] as? [[String: Any]] ?? [] {
            switch item["type"] as? String {
            case "text":
                parts.append(item["text"] as? String ?? "")
            case "image":
                let bytes = ((item["data"] as? String).flatMap { Data(base64Encoded: $0) })?.count ?? 0
                parts.append("[an image, \(item["mimeType"] as? String ?? "?"), \(bytes) bytes: --json gives its data]")
            default:
                parts.append(json(item))
            }
        }
        if parts.isEmpty, let structured = result["structuredContent"] { parts.append(json(structured)) }
        return (parts.joined(separator: "\n"), isError)
    }

    /// Pretty JSON, keys sorted.
    package static func json(_ value: Any) -> String {
        guard JSONSerialization.isValidJSONObject(value),
            let data = try? JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        else { return "\(value)" }
        return String(decoding: data, as: UTF8.self)
    }
}
