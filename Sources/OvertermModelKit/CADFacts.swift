import Foundation

/// What a STEP or IGES file says its lengths are, from its text: OpenCASCADE
/// reads the shapes and says them in the unit it is asked for, not in the
/// file's.
package enum CADFacts {
    package static func looksRight(_ bytes: UnsafeRawBufferPointer, _ format: ModelFormat) -> Bool {
        let head = String(decoding: bytes.prefix(4096), as: UTF8.self)
        switch format {
        case .step: return head.contains("ISO-10303-21")
        // The last of a line's 80 columns: its section and number.
        case .iges: return head.split(whereSeparator: \.isNewline).first.map { $0.count >= 73 && ["S", "C", "B"].contains(String($0.dropFirst(72).prefix(1))) } ?? false
        case .brep: return head.contains("DBRep_DrawableShape") || head.contains("CASCADE Topology")
        default: return false
        }
    }

    /// The first length unit a STEP file declares.
    package static func stepUnit(_ bytes: UnsafeRawBufferPointer) -> ModelUnit? {
        // "( LENGTH_UNIT ( ) NAMED_UNIT ( * ) SI_UNIT ( .MILLI., .METRE. ) )", in any
        // order and spacing; an inch is a CONVERSION_BASED_UNIT ( 'INCH', … ).
        // An inch is told by a millimetre's statement beside it: the one the
        // shapes are in is the one their context names.
        let named = contextUnits(bytes)
        var start = 0
        for _ in 0..<64 {
            guard let at = find("LENGTH_UNIT", in: bytes, from: start) else { return nil }
            start = at + 11
            var low = at
            while low > 0, bytes[low - 1] != 0x3B, at - low < 2000 { low -= 1 }
            var high = at
            while high < bytes.count, bytes[high] != 0x3B, high - at < 2000 { high += 1 }
            let statement = String(decoding: bytes[low..<high], as: UTF8.self).uppercased().filter { !$0.isWhitespace }
            if !named.isEmpty, let id = statement.split(separator: "=").first, id.hasPrefix("#"), !named.contains(String(id)) { continue }
            if let range = statement.range(of: "CONVERSION_BASED_UNIT('") {
                let name = statement[range.upperBound...].prefix { $0 != "'" }
                if name.contains("INCH") { return .inch }
                if name.contains("FOOT") || name.contains("FEET") { return .foot }
            }
            guard let range = statement.range(of: "SI_UNIT("), let end = statement[range.upperBound...].firstIndex(of: ")") else { continue }
            let words = statement[range.upperBound..<end].split(separator: ",")
            guard words.last == ".METRE." else { continue }
            switch words.first {
            case ".MILLI.": return .millimeter
            case ".CENTI.": return .centimeter
            case ".MICRO.": return .micron
            case ".KILO.": return .kilometer
            case "$", ".METRE.": return .meter
            default: continue
            }
        }
        return nil
    }

    /// "GLOBAL_UNIT_ASSIGNED_CONTEXT((#12,#13,#14))": the units named first.
    private static func contextUnits(_ bytes: UnsafeRawBufferPointer) -> Set<String> {
        guard let at = find("GLOBAL_UNIT_ASSIGNED_CONTEXT", in: bytes, from: 0) else { return [] }
        let list = String(decoding: bytes[at..<min(at + 400, bytes.count)], as: UTF8.self).prefix { $0 != ")" }.filter { !$0.isWhitespace }
        return Set(list.drop { $0 != "#" }.split(separator: ",").filter { $0.hasPrefix("#") }.map(String.init))
    }

    /// IGES' global section: its 14th field, 1 inches, 2 millimetres, …
    package static func igesUnit(_ bytes: UnsafeRawBufferPointer) -> ModelUnit? {
        var text = ""
        for line in String(decoding: bytes.prefix(1 << 16), as: UTF8.self).split(whereSeparator: \.isNewline) {
            guard line.count >= 73 else { continue }
            if line.dropFirst(72).first == "G" { text += line.prefix(72) }
        }
        var fields: [String] = []
        var rest = Substring(text)
        var delimiter: Character = ","
        while !rest.isEmpty, fields.count < 14 {
            // "5Hhello" is a word of five letters, whatever is in it.
            let digits = rest.prefix { $0.isNumber }
            var field = ""
            if !digits.isEmpty, rest.dropFirst(digits.count).first == "H", let length = Int(digits), length < 4096 {
                field = String(rest.dropFirst(digits.count + 1).prefix(length))
                rest = rest.dropFirst(digits.count + 1 + length)
                if fields.isEmpty, let first = field.first { delimiter = first }
            }
            let more = rest.prefix { $0 != delimiter && $0 != ";" }
            field += more.trimmingCharacters(in: .whitespaces)
            fields.append(field)
            rest = rest.dropFirst(more.count + 1)
        }
        guard fields.count == 14 else { return nil }
        switch fields[13] {
        case "1": return .inch
        case "2": return .millimeter
        case "4": return .foot
        case "6": return .meter
        case "7": return .kilometer
        case "9": return .micron
        case "10": return .centimeter
        default: return nil
        }
    }

    private static func find(_ text: StaticString, in bytes: UnsafeRawBufferPointer, from start: Int) -> Int? {
        guard start < bytes.count, let base = bytes.baseAddress else { return nil }
        return text.withUTF8Buffer { word in
            guard let word = word.baseAddress, let at = memmem(base + start, bytes.count - start, word, text.utf8CodeUnitCount) else { return nil }
            return UnsafeRawPointer(at) - base
        }
    }
}
