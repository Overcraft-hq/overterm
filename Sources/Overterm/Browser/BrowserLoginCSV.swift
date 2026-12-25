import Foundation

/// A password export read in memory (R12): Chrome's and Brave's
/// (`name,url,username,password,note`), Safari's
/// (`Title,URL,Username,Password,Notes,OTPAuth`), 1Password's
/// (`Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes`) and
/// Firefox's (`"url","username","password",…`). The file is never copied:
/// its bytes are read once and dropped; only the logins go on, each to the
/// keychain. Pure.
package enum BrowserLoginCSV {
    package enum Format: String, Sendable {
        case chrome = "Chrome or Brave"
        case safari = "Safari"
        case onePassword = "1Password"
        case firefox = "Firefox"
        case other = "a CSV"
    }

    package struct Row: Equatable, Sendable {
        package let origin: BrowserLoginOrigin
        package let username: String
        package let password: String
    }

    package struct Result: Equatable, Sendable {
        package var format: Format
        package var rows: [Row]
        /// Rows passed over: no web address, an app's (android://), no password.
        package var skipped: Int
    }

    package enum Failure: Error, Equatable {
        /// No url, username and password columns.
        case notAPasswordExport
        case unreadable
    }

    package static func parse(_ data: Data) -> Swift.Result<Result, Failure> {
        guard var text = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .utf16) else { return .failure(.unreadable) }
        if text.hasPrefix("\u{FEFF}") { text.removeFirst() }
        return parse(text)
    }

    package static func parse(_ text: String) -> Swift.Result<Result, Failure> {
        let table = records(text)
        guard let header = table.first else { return .failure(.notAPasswordExport) }
        let names = header.map { $0.trimmingCharacters(in: .whitespaces).lowercased() }
        func column(_ candidates: [String]) -> Int? { candidates.lazy.compactMap { names.firstIndex(of: $0) }.first }
        guard let url = column(["url", "website", "login_uri", "location", "web site"]), let password = column(["password", "login_password"]) else {
            return .failure(.notAPasswordExport)
        }
        let username = column(["username", "login", "login_username", "user name", "email"])
        var result = Result(format: format(names), rows: [], skipped: 0)
        var seen = Set<String>()
        for record in table.dropFirst() {
            if record.allSatisfy({ $0.trimmingCharacters(in: .whitespaces).isEmpty }) { continue }
            let address = field(record, url).trimmingCharacters(in: .whitespaces)
            let secret = field(record, password)
            guard !secret.isEmpty, let origin = BrowserLoginOrigin(url: URL(string: address)) else {
                result.skipped += 1
                continue
            }
            let user = username.map { field(record, $0) } ?? ""
            // The same login twice in one file: the later one.
            let key = "\(origin.key)\n\(user)"
            if seen.contains(key) { result.rows.removeAll { "\($0.origin.key)\n\($0.username)" == key } }
            seen.insert(key)
            result.rows.append(Row(origin: origin, username: user, password: secret))
        }
        return .success(result)
    }

    private static func field(_ record: [String], _ index: Int) -> String { index < record.count ? record[index] : "" }

    private static func format(_ names: [String]) -> Format {
        let set = Set(names)
        if set.contains("otpauth") && set.contains("favorite") { return .onePassword }
        if set.contains("otpauth") && set.contains("title") { return .safari }
        if set.contains("name") && set.contains("url") && set.contains("username") { return .chrome }
        if set.contains("httprealm") || set.contains("formactionorigin") { return .firefox }
        return .other
    }

    /// RFC 4180: commas, quoted fields with `""` for a quote, line breaks
    /// inside quotes, CRLF or LF.
    package static func records(_ text: String) -> [[String]] {
        var records: [[String]] = []
        var record: [String] = []
        var field = ""
        var quoted = false
        var iterator = text.unicodeScalars.makeIterator()
        var pending: Unicode.Scalar?
        func next() -> Unicode.Scalar? {
            if let scalar = pending {
                pending = nil
                return scalar
            }
            return iterator.next()
        }
        while let scalar = next() {
            if quoted {
                if scalar == "\"" {
                    if let following = next() {
                        if following == "\"" {
                            field.unicodeScalars.append("\"")
                        } else {
                            quoted = false
                            pending = following
                        }
                    } else {
                        quoted = false
                    }
                } else {
                    field.unicodeScalars.append(scalar)
                }
                continue
            }
            switch scalar {
            case "\"" where field.isEmpty: quoted = true
            case ",":
                record.append(field)
                field = ""
            case "\r", "\n":
                if scalar == "\r", let following = next(), following != "\n" { pending = following }
                record.append(field)
                field = ""
                records.append(record)
                record = []
            default: field.unicodeScalars.append(scalar)
            }
        }
        if !field.isEmpty || !record.isEmpty {
            record.append(field)
            records.append(record)
        }
        return records
    }
}
