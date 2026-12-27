import Foundation
import UniformTypeIdentifiers

/// A request as it will go out: what the file says, the folders' and the
/// collection's headers and auth around it, every `{{variable}}` filled in,
/// the body made. Pure — nothing is sent, so tests and `Copy as cURL` see
/// exactly what Send would.
package struct APIRequestPlan: Equatable, Sendable {
    package var method: String
    package var url: URL
    /// In order, names as written; a later one replaces an earlier one of
    /// the same name, case aside.
    package var headers: [(name: String, value: String)]
    package var body: Data?
    /// The parts of a multipart body, kept for display and cURL.
    package var multipart: [MultipartPart] = []
    /// Variables the request uses that nothing defines.
    package var unresolved: [String] = []

    package static func == (a: APIRequestPlan, b: APIRequestPlan) -> Bool {
        a.method == b.method && a.url == b.url && a.headers.map(\.name) == b.headers.map(\.name)
            && a.headers.map(\.value) == b.headers.map(\.value) && a.body == b.body && a.multipart == b.multipart
            && a.unresolved == b.unresolved
    }

    package struct MultipartPart: Equatable, Sendable {
        package var name: String
        package var value: String?
        package var file: URL?
        package var contentType: String?
    }

    package enum Problem: LocalizedError, Equatable {
        case badURL(String)
        case unsupportedAuth(String)
        case missingFile(String)
        case badGraphQLVariables(String)
        case awsProfile(String)

        package var errorDescription: String? {
            switch self {
            case .awsProfile(let name):
                "Overterm doesn't read AWS profiles (“\(name)”) — put the access key and secret in the request's auth, from the environment's secrets, or run this request with bru."
            case .badURL(let url): "“\(url)” isn't a URL."
            case .unsupportedAuth(let mode): "Overterm doesn't send \(mode) auth yet — run this request with bru."
            case .missingFile(let path): "The file \(path) isn't there."
            case .badGraphQLVariables(let detail): "The GraphQL variables aren't JSON: \(detail)"
            }
        }
    }

    package func header(_ name: String) -> String? {
        headers.last { $0.name.caseInsensitiveCompare(name) == .orderedSame }?.value
    }

    /// Everything around a request file that decides how it is sent.
    package struct Context: Sendable {
        package var collectionRoot: URL?
        /// collection.bru, then each folder.bru from the outside in.
        package var collectionFile: BruFile?
        package var folderFiles: [BruFile] = []
        package var variables = APIVariables()
        /// Headers a pre-request script deleted (lower case): gone even when
        /// the collection or a folder sets them.
        package var removedHeaders: Set<String> = []
        /// When AWS Sig v4 signs it; nil, now. A test's fixed moment.
        package var signedAt: Date?
    }

    package static func make(_ file: BruFile, context: Context) throws -> APIRequestPlan {
        // The context brings the environment, the runtime and process.env;
        // the files bring their own layers.
        let vars = layered(file, context: context)
        let fill = { vars.interpolate($0) }

        // The URL: variables, then :path params, then the query.
        let address = addressText(file, variables: vars)

        // Headers: the collection's, each folder's, the request's — and
        // auth, which may add one or a query parameter.
        var headers: [(name: String, value: String)] = []
        func add(_ pairs: [BruPair]) {
            for pair in pairs where pair.enabled {
                headers.removeAll { $0.name.caseInsensitiveCompare(pair.key) == .orderedSame }
                headers.append((pair.key, fill(pair.value)))
            }
        }
        add(context.collectionFile?.headers ?? [])
        context.folderFiles.forEach { add($0.headers) }
        add(file.headers)
        headers.removeAll { context.removedHeaders.contains($0.name.lowercased()) }

        let (authFile, authMode) = effectiveAuth(file, context: context)
        switch authMode {
        case .none, .inherit: break
        case .bearer:
            let token = fill(authFile.value("token", in: "auth:bearer") ?? "")
            if !token.isEmpty { add([BruPair(key: "Authorization", value: "Bearer \(token)")]) }
        case .basic:
            let user = fill(authFile.value("username", in: "auth:basic") ?? "")
            let password = fill(authFile.value("password", in: "auth:basic") ?? "")
            add([BruPair(key: "Authorization", value: "Basic " + Data("\(user):\(password)".utf8).base64EncodedString())])
        case .apikey:
            let key = fill(authFile.value("key", in: "auth:apikey") ?? "")
            let value = fill(authFile.value("value", in: "auth:apikey") ?? "")
            // In the query, `placedURL` adds it.
            if !key.isEmpty, authFile.value("placement", in: "auth:apikey") != "queryparams" {
                add([BruPair(key: key, value: value)])
            }
        case .awsv4:
            // Signed last, over the headers and body as they go (`signAWS`).
            let keyID = fill(authFile.value("accessKeyId", in: "auth:awsv4") ?? "")
            let profile = fill(authFile.value("profileName", in: "auth:awsv4") ?? "")
            if keyID.isEmpty, !profile.isEmpty { throw Problem.awsProfile(profile) }
        default:
            throw Problem.unsupportedAuth(authMode.title)
        }

        guard let url = placedURL(file, address: address, variables: vars, authFile: authFile, authMode: authMode) else {
            throw Problem.badURL(address)
        }

        // The body.
        var body: Data?
        var parts: [MultipartPart] = []
        let mode = file.bodyMode
        switch mode {
        case .none: break
        case .json, .text, .xml, .sparql:
            body = Data(fill(file.body(mode) ?? "").utf8)
        case .graphql:
            var payload: [String: Any] = ["query": fill(file.body(.graphql) ?? "")]
            let variables = fill(file.graphQLVariables ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if !variables.isEmpty {
                do {
                    payload["variables"] = try JSONSerialization.jsonObject(with: Data(variables.utf8), options: [.fragmentsAllowed])
                } catch {
                    throw Problem.badGraphQLVariables(error.localizedDescription)
                }
            }
            body = try JSONSerialization.data(withJSONObject: payload, options: [.withoutEscapingSlashes])
        case .formUrlEncoded:
            body = Data(
                file.formFields.filter(\.enabled).map { "\(formEncode(fill($0.key)))=\(formEncode(fill($0.value)))" }.joined(
                    separator: "&"
                ).utf8)
        case .multipartForm:
            for field in file.multipartFields where field.enabled {
                let (value, type) = splitContentType(field.value)
                if let path = filePath(value) {
                    let fileURL = resolve(fill(path), against: context.collectionRoot)
                    guard FileManager.default.fileExists(atPath: fileURL.path) else { throw Problem.missingFile(fileURL.path) }
                    parts.append(MultipartPart(name: fill(field.key), file: fileURL, contentType: type ?? mimeType(of: fileURL)))
                } else {
                    parts.append(MultipartPart(name: fill(field.key), value: fill(value), contentType: type))
                }
            }
        case .file:
            if let chosen = file.pairs("body:file").first(where: \.enabled) {
                let (value, type) = splitContentType(chosen.value)
                if let path = filePath(value) {
                    let fileURL = resolve(fill(path), against: context.collectionRoot)
                    guard let data = try? Data(contentsOf: fileURL) else { throw Problem.missingFile(fileURL.path) }
                    body = data
                    if let type, !headers.contains(where: { $0.name.caseInsensitiveCompare("Content-Type") == .orderedSame }) {
                        headers.append(("Content-Type", type))
                    }
                }
            }
        }

        if !parts.isEmpty || mode == .multipartForm {
            let boundary = "----OvertermBoundary" + UUID().uuidString.replacingOccurrences(of: "-", with: "")
            headers.removeAll { $0.name.caseInsensitiveCompare("Content-Type") == .orderedSame }
            headers.append(("Content-Type", "multipart/form-data; boundary=\(boundary)"))
            body = try multipartBody(parts, boundary: boundary)
        } else if let type = mode.contentType,
            !headers.contains(where: { $0.name.caseInsensitiveCompare("Content-Type") == .orderedSame })
        {
            headers.append(("Content-Type", type))
        }

        if authMode == .awsv4 {
            headers = signAWS(headers, method: file.method, url: url, body: body, auth: authFile, fill: fill, date: context.signedAt ?? Date())
        }

        return APIRequestPlan(
            method: file.method, url: url, headers: headers, body: body, multipart: parts, unresolved: unresolved(file, variables: vars))
    }

    /// AWS Signature Version 4 over the request as it will go (API-G4):
    /// Bruno's `auth:awsv4` — access key, secret, session token, service,
    /// region — through `S3Signer`, the path encoded twice as AWS signs for
    /// every service but S3. With no access key, left unsigned: the server
    /// says so.
    package static func signAWS(
        _ headers: [(name: String, value: String)], method: String, url: URL, body: Data?, auth: BruFile, fill: (String) -> String, date: Date
    ) -> [(name: String, value: String)] {
        func value(_ key: String) -> String { fill(auth.value(key, in: "auth:awsv4") ?? "").trimmingCharacters(in: .whitespaces) }
        let keyID = value("accessKeyId")
        guard !keyID.isEmpty else { return headers }
        let token = value("sessionToken")
        let service = value("service").isEmpty ? "execute-api" : value("service")
        var signer = S3Signer(
            accessKey: keyID, secretKey: value("secretAccessKey"), sessionToken: token.isEmpty ? nil : token,
            region: value("region").isEmpty ? "us-east-1" : value("region"), service: service)
        signer.pathEncodedTwice = service != "s3"
        // What the signature covers: these headers, as they are sent; those
        // it adds replace any of the same name.
        var unsigned = headers
        let added = ["authorization", "x-amz-date", "x-amz-content-sha256", "x-amz-security-token", "host"]
        unsigned.removeAll { added.contains($0.name.lowercased()) }
        let signed = signer.sign(
            method: method.uppercased(), url: url, headers: Dictionary(unsigned.map { ($0.name, $0.value) }, uniquingKeysWith: { $1 }),
            payloadHash: S3Signer.sha256(body ?? Data()), date: date)
        var out = unsigned
        for name in signed.keys.sorted() where !unsigned.contains(where: { $0.name == name }) { out.append((name, signed[name]!)) }
        return out
    }

    /// Where Send would go — variables, :path params, an API key in the
    /// query — as `make` works it out, without making the body: no file a
    /// multipart or file body names is read. The address bar's and the
    /// certificate's, worked out after every pause in typing; nil when it
    /// isn't a URL.
    package static func url(_ file: BruFile, context: Context) -> URL? {
        let vars = layered(file, context: context)
        let (authFile, authMode) = effectiveAuth(file, context: context)
        return placedURL(file, address: addressText(file, variables: vars), variables: vars, authFile: authFile, authMode: authMode)
    }

    /// The variables `make` fills the request in with: the context's, the
    /// collection's, the folders' and the request's own — a WebSocket
    /// message's too.
    package static func variables(_ file: BruFile, context: Context) -> APIVariables { layered(file, context: context) }

    /// The context's variables with the files' own layers on them.
    private static func layered(_ file: BruFile, context: Context) -> APIVariables {
        var vars = context.variables
        vars.collection = APIVariables.map(context.collectionFile?.preRequestVars ?? [])
        vars.folders = context.folderFiles.map { APIVariables.map($0.preRequestVars) }
        vars.request = APIVariables.map(file.preRequestVars)
        return vars
    }

    /// The URL's text: variables filled in, then :path params; `http://`
    /// when it names no scheme.
    private static func addressText(_ file: BruFile, variables vars: APIVariables) -> String {
        var address = vars.interpolate(file.url).trimmingCharacters(in: .whitespaces)
        for param in file.pathParams where param.enabled {
            address = replacePathParam(param.key, with: vars.interpolate(param.value), in: address)
        }
        if !address.isEmpty, !address.contains("://") { address = "http://" + address }
        return address
    }

    /// `address` as a URL, with an API key placed in the query added.
    private static func placedURL(
        _ file: BruFile, address: String, variables vars: APIVariables, authFile: BruFile, authMode: BruFile.AuthMode
    ) -> URL? {
        guard var url = makeURL(address, encode: file.encodesURL) else { return nil }
        guard authMode == .apikey, authFile.value("placement", in: "auth:apikey") == "queryparams" else { return url }
        let key = vars.interpolate(authFile.value("key", in: "auth:apikey") ?? "")
        let value = vars.interpolate(authFile.value("value", in: "auth:apikey") ?? "")
        guard !key.isEmpty, var components = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url }
        components.queryItems = (components.queryItems ?? []) + [URLQueryItem(name: key, value: value)]
        url = components.url ?? url
        return url
    }

    /// The variables the request's URL and headers use that nothing defines
    /// — what `make` would put in `unresolved`, without making the rest: the
    /// address bar's warning line, before Send, even for a request `make`
    /// would refuse.
    package static func unresolved(_ file: BruFile, context: Context) -> [String] {
        unresolved(file, variables: layered(file, context: context))
    }

    private static func unresolved(_ file: BruFile, variables vars: APIVariables) -> [String] {
        var unresolved = vars.unresolved(in: file.url)
        for pair in file.headers where pair.enabled {
            for name in vars.unresolved(in: pair.value) where !unresolved.contains(name) { unresolved.append(name) }
        }
        return unresolved
    }

    /// The request's auth, or — `inherit` — the nearest folder's that says
    /// one, else the collection's.
    package static func effectiveAuth(_ file: BruFile, context: Context) -> (BruFile, BruFile.AuthMode) {
        guard file.authMode == .inherit else { return (file, file.authMode) }
        for folder in context.folderFiles.reversed() where folder.has("auth") {
            let mode = folder.defaultAuthMode
            if mode != .inherit { return (folder, mode) }
        }
        if let collection = context.collectionFile, collection.has("auth") { return (collection, collection.defaultAuthMode) }
        return (file, .none)
    }

    // MARK: Pieces

    /// `/users/:id` with `id` → `/users/42`; only whole path segments.
    package static func replacePathParam(_ name: String, with value: String, in address: String) -> String {
        let queryStart = address.firstIndex(where: { $0 == "?" || $0 == "#" }) ?? address.endIndex
        let path = address[..<queryStart]
        let rest = address[queryStart...]
        let segments = path.components(separatedBy: "/").map { $0 == ":\(name)" ? value : $0 }
        return segments.joined(separator: "/") + rest
    }

    /// Parsed as given when it already is a URL; else with what isn't
    /// allowed in one percent-encoded (spaces, non-ASCII), as Bruno's
    /// encodeUrl does — `%` already there is left alone.
    package static func makeURL(_ address: String, encode: Bool) -> URL? {
        guard !address.isEmpty else { return nil }
        if let url = URL(string: address), url.scheme != nil, url.host != nil { return url }
        guard encode else { return nil }
        var allowed = CharacterSet.urlQueryAllowed
        allowed.insert("%")
        allowed.insert("#")
        return address.addingPercentEncoding(withAllowedCharacters: allowed).flatMap(URL.init(string:))
    }

    /// application/x-www-form-urlencoded, as Bruno's (qs) writes it.
    package static func formEncode(_ text: String) -> String {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        return text.addingPercentEncoding(withAllowedCharacters: allowed) ?? text
    }

    /// `@file(path)` → path.
    package static func filePath(_ value: String) -> String? {
        let trimmed = value.trimmingCharacters(in: .whitespaces)
        guard trimmed.hasPrefix("@file("), trimmed.hasSuffix(")") else { return nil }
        return String(trimmed.dropFirst(6).dropLast())
    }

    /// `value @contentType(type)` → (value, type).
    package static func splitContentType(_ value: String) -> (String, String?) {
        guard let marker = value.range(of: " @contentType("), value.hasSuffix(")") else { return (value, nil) }
        let type = value[marker.upperBound..<value.index(before: value.endIndex)]
        return (String(value[..<marker.lowerBound]), String(type))
    }

    package static func resolve(_ path: String, against root: URL?) -> URL {
        let expanded = (path as NSString).expandingTildeInPath
        if expanded.hasPrefix("/") { return URL(fileURLWithPath: expanded) }
        return (root ?? URL(fileURLWithPath: FileManager.default.currentDirectoryPath)).appendingPathComponent(expanded)
    }

    package static func mimeType(of url: URL) -> String {
        UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
    }

    package static func multipartBody(_ parts: [MultipartPart], boundary: String) throws -> Data {
        var data = Data()
        for part in parts {
            data.append(Data("--\(boundary)\r\n".utf8))
            if let file = part.file {
                let name = part.name.replacingOccurrences(of: "\"", with: "%22", options: .literal)
                data.append(Data("Content-Disposition: form-data; name=\"\(name)\"; filename=\"\(file.lastPathComponent)\"\r\n".utf8))
                data.append(Data("Content-Type: \(part.contentType ?? "application/octet-stream")\r\n\r\n".utf8))
                data.append(try Data(contentsOf: file))
            } else {
                data.append(Data("Content-Disposition: form-data; name=\"\(part.name.replacingOccurrences(of: "\"", with: "%22", options: .literal))\"\r\n".utf8))
                if let type = part.contentType { data.append(Data("Content-Type: \(type)\r\n".utf8)) }
                data.append(Data("\r\n".utf8))
                data.append(Data((part.value ?? "").utf8))
            }
            data.append(Data("\r\n".utf8))
        }
        data.append(Data("--\(boundary)--\r\n".utf8))
        return data
    }

    // MARK: cURL

    /// The request as a cURL command, one option a line.
    package var curl: String {
        func quote(_ text: String) -> String { "'" + text.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'" }
        var lines = ["curl -X \(method) \(quote(url.absoluteString))"]
        for header in headers where !(header.name.lowercased() == "content-type" && !multipart.isEmpty) {
            lines.append("-H \(quote("\(header.name): \(header.value)"))")
        }
        if !multipart.isEmpty {
            for part in multipart {
                if let file = part.file {
                    lines.append("-F \(quote("\(part.name)=@\(file.path)"))")
                } else {
                    lines.append("-F \(quote("\(part.name)=\(part.value ?? "")"))")
                }
            }
        } else if let body {
            let text = String(data: body, encoding: .utf8) ?? "<\(body.count) bytes>"
            lines.append("--data-raw \(quote(text))")
        }
        return lines.joined(separator: " \\\n  ")
    }
}
