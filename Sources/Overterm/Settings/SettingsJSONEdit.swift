import Foundation

/// An edit of settings.json that is sure to have happened: in place where
/// the text allows — `setting`'s lines first, then the member itself,
/// wherever it stands on its line and however often —, and looked at again
/// before it is called done. Only a text no edit in place gets right is
/// written whole.
extension SettingsJSON {
    /// `text` with `key` set to `json`, or without it. Every other key
    /// stays, one Overterm doesn't know and a value it can't use too. The
    /// comments go only when the whole file has to be written again. Nil
    /// when the text doesn't parse.
    package static func edited(_ text: String, key: String, json: String?, members: [(name: String, json: String)]? = nil) -> String? {
        guard var wanted = try? object(from: text) else { return nil }
        if let json {
            guard let value = try? object(from: "{\"value\": \(json)}")["value"] else { return nil }
            wanted[key] = value
        } else {
            wanted[key] = nil
        }
        let goal = canonical(wanted)
        func isDone(_ edited: String) -> Bool {
            guard let goal, let read = try? object(from: edited), canonical(read) == goal else { return false }
            // Written twice, another reader may go by the other one.
            return (topMembers(edited)?.members.filter { $0.name == key }.count ?? 1) <= 1
        }
        if let edited = setting(text, key: key, json: json, members: members), isDone(edited) { return edited }
        if let edited = settingMember(text, key: key, json: json), isDone(edited) { return edited }
        // Nothing but comments yet: they stay above.
        if topMembers(text) == nil, let edited = settingMember(text + "\n{\n}\n", key: key, json: json), isDone(edited) { return edited }
        // Nothing of the file is left out in silence: not written then.
        guard let whole = self.text(ofObject: wanted), isDone(whole) else { return nil }
        return whole
    }

    /// A parsed file written whole again, sorted: what it holds, not only
    /// what Overterm understands of it.
    private static func text(ofObject object: [String: Any]) -> String? {
        var lines: [String] = []
        for key in object.keys.sorted() {
            guard let value = canonical(object[key]!) else { return nil }
            lines.append("  \(SettingValue.string(key).json): \(value)")
        }
        return lines.isEmpty ? "{\n}\n" : "{\n" + lines.joined(separator: ",\n") + "\n}\n"
    }

    /// A parsed value as JSON on one line, its keys sorted: the same text
    /// for the same value, whatever a setting makes of it. What JSON has no
    /// word for is said in JSON5's (`Infinity`, `NaN`), which the file is
    /// read with. Nil only for what no parsed file holds.
    package static func canonical(_ value: Any) -> String? {
        if JSONSerialization.isValidJSONObject([value]) {
            guard let data = try? JSONSerialization.data(withJSONObject: [value], options: [.sortedKeys, .withoutEscapingSlashes]) else { return nil }
            return String(String(decoding: data, as: UTF8.self).dropFirst().dropLast())
        }
        if let object = value as? [String: Any] {
            var members: [String] = []
            for key in object.keys.sorted() {
                guard let name = canonical(key), let written = canonical(object[key]!) else { return nil }
                members.append(name + ":" + written)
            }
            return "{" + members.joined(separator: ",") + "}"
        }
        if let list = value as? [Any] {
            let items = list.compactMap(canonical)
            return items.count == list.count ? "[" + items.joined(separator: ",") + "]" : nil
        }
        guard let number = value as? Double, !number.isFinite else { return nil }
        return number.isNaN ? "NaN" : number > 0 ? "Infinity" : "-Infinity"
    }

    // MARK: Members

    /// A member of the file's object: its key's start and its value's range.
    private struct Member {
        let name: String
        let start: String.Index
        let value: Range<String.Index>
    }

    /// The member itself changed, taken out or added; all around it, on its
    /// own line too, stays. Of a key written several times one is left.
    private static func settingMember(_ text: String, key: String, json: String?) -> String? {
        var text = text
        while true {
            guard let (open, members) = topMembers(text) else { return nil }
            let same = members.indices.filter { members[$0].name == key }
            guard let json else {
                guard let first = same.first else { return text }
                remove(first, of: members, from: &text)
                continue
            }
            if same.count > 1 {
                remove(same[0], of: members, from: &text)
                continue
            }
            if let only = same.first {
                text.replaceSubrange(members[only].value, with: json)
            } else if let last = members.last {
                text.insert(contentsOf: ", " + SettingValue.string(key).json + ": " + json, at: last.value.upperBound)
            } else {
                text.insert(contentsOf: " " + SettingValue.string(key).json + ": " + json + " ", at: text.index(after: open))
            }
            return text
        }
    }

    /// Takes the member out, with one comma: the one after it, else the one
    /// before. A comment beside it stays; a line left with nothing goes.
    private static func remove(_ index: Int, of members: [Member], from text: inout String) {
        let member = members[index]
        var cuts = [member.start..<member.value.upperBound]
        let after = skipped(text, from: member.value.upperBound)
        if after < text.endIndex, text[after] == "," {
            cuts.append(after..<text.index(after: after))
        } else if index > 0 {
            let comma = skipped(text, from: members[index - 1].value.upperBound)
            if text[comma] == "," { cuts.append(comma..<text.index(after: comma)) }
        }
        let place = text.distance(from: text.startIndex, to: member.start)
        var gone = 0
        for cut in cuts.sorted(by: { $0.lowerBound > $1.lowerBound }) {
            if cut.lowerBound < member.start { gone += text.distance(from: cut.lowerBound, to: cut.upperBound) }
            text.removeSubrange(cut)
        }
        let at = text.index(text.startIndex, offsetBy: place - gone)
        let line = text.lineRange(for: at..<at)
        if text[line].allSatisfy(\.isWhitespace), line.lowerBound > text.startIndex, line.upperBound < text.endIndex {
            text.removeSubrange(line)
        } else if at < text.endIndex, text[at] == " ", at > text.startIndex, text[text.index(before: at)] == " " {
            text.remove(at: at)
        }
    }

    /// Past white space and comments.
    private static func skipped(_ text: String, from start: String.Index) -> String.Index {
        var i = start
        while i < text.endIndex {
            if text[i].isWhitespace {
                i = text.index(after: i)
            } else if text[i...].hasPrefix("//") {
                i = text[i...].firstIndex(where: \.isNewline) ?? text.endIndex
            } else if text[i...].hasPrefix("/*") {
                i = text[text.index(i, offsetBy: 2)...].range(of: "*/")?.upperBound ?? text.endIndex
            } else {
                break
            }
        }
        return i
    }

    /// Past the string whose quote, `"` or JSON5's `'`, is at `start`.
    private static func pastString(_ text: String, from start: String.Index) -> String.Index? {
        var i = text.index(after: start)
        while i < text.endIndex {
            if text[i] == "\\" {
                i = text.index(i, offsetBy: 2, limitedBy: text.endIndex) ?? text.endIndex
            } else if text[i] == text[start] {
                return text.index(after: i)
            } else {
                i = text.index(after: i)
            }
        }
        return nil
    }

    /// The members of the file's object, in order, and where it opens. Nil
    /// for a text not laid out as one.
    private static func topMembers(_ text: String) -> (open: String.Index, members: [Member])? {
        let open = skipped(text, from: text.startIndex)
        guard open < text.endIndex, text[open] == "{" else { return nil }
        var members: [Member] = []
        var i = skipped(text, from: text.index(after: open))
        while i < text.endIndex, text[i] != "}" {
            let start = i
            let name: String
            if text[i] == "\"" || text[i] == "'" {
                guard let end = pastString(text, from: i), let parsed = try? array(from: "[" + text[i..<end] + "]").first as? String else { return nil }
                name = parsed
                i = end
            } else {
                while i < text.endIndex, text[i] != ":", text[i] != "/", !text[i].isWhitespace { i = text.index(after: i) }
                name = String(text[start..<i])
            }
            i = skipped(text, from: i)
            guard i < text.endIndex, text[i] == ":" else { return nil }
            i = skipped(text, from: text.index(after: i))
            let from = i
            var end = i
            var depth = 0
            while i < text.endIndex {
                let char = text[i]
                if depth == 0, char == "," || char == "}" { break }
                if char == "\"" || char == "'" {
                    guard let past = pastString(text, from: i) else { return nil }
                    i = past
                } else {
                    if char == "{" || char == "[" { depth += 1 }
                    if char == "}" || char == "]" { depth -= 1 }
                    i = text.index(after: i)
                }
                end = i
                i = skipped(text, from: i)
            }
            guard i < text.endIndex, from < end else { return nil }
            members.append(Member(name: name, start: start, value: from..<end))
            if text[i] == "," { i = skipped(text, from: text.index(after: i)) }
        }
        return i < text.endIndex ? (open, members) : nil
    }
}
