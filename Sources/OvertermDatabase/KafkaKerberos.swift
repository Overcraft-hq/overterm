import Foundation
import GSS

/// SASL GSSAPI (Kerberos) through macOS's own GSS.framework: the ticket is
/// the one `kinit` got on this Mac (its default cache, or the principal the
/// connection names); Overterm keeps no password or keytab for it. The
/// exchange is RFC 4752's: the context's tokens until it is established,
/// then the broker's wrapped offer of security layers, answered "none".
/// GSS blocks while it asks the KDC for the broker's ticket, so each step
/// runs on a queue of its own, never on Swift's cooperative threads.
package enum KafkaKerberos {
    /// The broker's service principal as GSS takes it: `kafka@broker-host`.
    package static func serviceName(_ service: String, host: String) -> String {
        let service = service.trimmingCharacters(in: .whitespaces)
        var host = host.trimmingCharacters(in: .whitespaces)
        if host.hasPrefix("["), host.hasSuffix("]") { host = String(host.dropFirst().dropLast()) }
        return "\(service.isEmpty ? "kafka" : service)@\(host)"
    }

    /// The answer to the broker's offer (RFC 4752, 3.1): its four bytes
    /// unwrapped, "no security layer" picked — Kafka offers no other —
    /// and no authorization identity.
    package static func layerReply(_ offer: [UInt8]) throws -> [UInt8] {
        guard offer.count == 4 else { throw DatabaseError.failed("Kerberos: the broker's security-layer offer isn't 4 bytes.") }
        guard offer[0] & 1 != 0 else {
            throw DatabaseError.failed("Kerberos: the broker wants a security layer (integrity or privacy) Overterm doesn't speak — use TLS for that.")
        }
        return [1, 0, 0, 0]
    }

    /// Signs in: `round` sends a token by SaslAuthenticate and gives the
    /// broker's answer.
    package static func authenticate(
        service: String, host: String, principal: String, isolation: isolated (any Actor)? = #isolation,
        round: ([UInt8]) async throws -> [UInt8]
    ) async throws {
        let context = try await GSSContext.make(target: serviceName(service, host: host), principal: principal)
        defer { context.release() }
        var input: [UInt8]? = nil
        while true {
            let step = try await context.step(input)
            if step.done {
                // The last token, if the mechanism had one, else an empty
                // message: the broker answers with its wrapped offer.
                let offer = try await round(step.output)
                let reply = try layerReply(try await context.unwrap(offer))
                _ = try await round(try await context.wrap(reply))
                return
            }
            input = try await round(step.output)
        }
    }
}

/// One GSS security context, used by one sign-in at a time on its queue.
private final class GSSContext: @unchecked Sendable {
    private static let queue = DispatchQueue(label: "overterm.kafka.gss")
    /// GSS_S_CONTINUE_NEEDED, a macro Swift doesn't import.
    private static let continueNeeded: OM_uint32 = 1
    /// The OIDs by their bytes — GSS compares them by value, and its own
    /// globals aren't concurrency-safe to Swift: GSS_C_NT_HOSTBASED_SERVICE
    /// (1.2.840.113554.1.2.1.4), GSS_C_NT_USER_NAME (…1.2.1.1), Kerberos 5
    /// (1.2.840.113554.1.2.2).
    private static let hostbasedService: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x12, 0x01, 0x02, 0x01, 0x04]
    private static let userName: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x12, 0x01, 0x02, 0x01, 0x01]
    private static let krb5: [UInt8] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x12, 0x01, 0x02, 0x02]

    private static func oid<R>(_ bytes: [UInt8], _ body: (gss_OID) -> R) -> R {
        var bytes = bytes
        return bytes.withUnsafeMutableBytes { raw in
            var desc = gss_OID_desc(length: OM_uint32(raw.count), elements: raw.baseAddress)
            return withUnsafeMutablePointer(to: &desc) { body($0) }
        }
    }
    private var name: gss_name_t?
    private var credential: gss_cred_id_t?
    private var context: gss_ctx_id_t?
    private let target: String

    private init(target: String) { self.target = target }

    static func make(target: String, principal: String) async throws -> GSSContext {
        let made = GSSContext(target: target)
        try await made.run {
            var minor: OM_uint32 = 0
            var buffer = Array(target.utf8)
            let major = buffer.withUnsafeMutableBytes { raw -> OM_uint32 in
                var desc = gss_buffer_desc(length: raw.count, value: raw.baseAddress)
                return Self.oid(Self.hostbasedService) { gss_import_name(&minor, &desc, $0, &made.name) }
            }
            guard major == GSS_S_COMPLETE else { throw Self.failure("the broker's name \(target)", major, minor) }
            let who = principal.trimmingCharacters(in: .whitespaces)
            guard !who.isEmpty else {
                // The default ticket, acquired first: without one GSS says
                // only that a file or cache is missing.
                let acquired = gss_acquire_cred(
                    &minor, nil, OM_uint32(truncatingIfNeeded: GSS_C_INDEFINITE), nil, gss_cred_usage_t(GSS_C_INITIATE), &made.credential, nil, nil)
                guard acquired == GSS_S_COMPLETE else { throw Self.failure("a ticket", acquired, minor, noTicket: true) }
                try made.checkTicket("a ticket")
                return
            }
            var user: gss_name_t?
            var userBytes = Array(who.utf8)
            let named = userBytes.withUnsafeMutableBytes { raw -> OM_uint32 in
                var desc = gss_buffer_desc(length: raw.count, value: raw.baseAddress)
                return Self.oid(Self.userName) { gss_import_name(&minor, &desc, $0, &user) }
            }
            guard named == GSS_S_COMPLETE, let user else { throw Self.failure("the principal \(who)", named, minor) }
            defer {
                var name: gss_name_t? = user
                gss_release_name(&minor, &name)
            }
            let acquired = gss_acquire_cred(&minor, user, OM_uint32(truncatingIfNeeded: GSS_C_INDEFINITE), nil, gss_cred_usage_t(GSS_C_INITIATE), &made.credential, nil, nil)
            guard acquired == GSS_S_COMPLETE else { throw Self.failure("a ticket for \(who)", acquired, minor, noTicket: true) }
            try made.checkTicket("a ticket for \(who)")
        }
        return made
    }

    /// macOS acquires a credential lazily: asking its lifetime makes it
    /// find the ticket, so none is said before anything is sent.
    private func checkTicket(_ doing: String) throws {
        var minor: OM_uint32 = 0
        var lifetime: OM_uint32 = 0
        let major = gss_inquire_cred(&minor, credential, nil, &lifetime, nil, nil)
        guard major == GSS_S_COMPLETE, lifetime > 0 else { throw Self.failure(doing, major, minor, noTicket: true) }
    }

    /// One `gss_init_sec_context`: the token to send, and whether the
    /// context is established.
    func step(_ input: [UInt8]?) async throws -> (output: [UInt8], done: Bool) {
        try await run { [self] in
            var minor: OM_uint32 = 0
            var output = gss_buffer_desc()
            defer { gss_release_buffer(&minor, &output) }
            guard let name else { throw DatabaseError.failed("Kerberos: no name for \(target).") }
            var bytes = input ?? []
            let flags = OM_uint32(GSS_C_MUTUAL_FLAG | GSS_C_SEQUENCE_FLAG)
            let major = bytes.withUnsafeMutableBytes { raw -> OM_uint32 in
                var desc = gss_buffer_desc(length: raw.count, value: raw.baseAddress)
                return withUnsafeMutablePointer(to: &desc) { pointer in
                    Self.oid(Self.krb5) { mechanism in
                        gss_init_sec_context(
                            &minor, credential, &context, name, mechanism, flags, 0, nil, input == nil ? nil : pointer, nil, &output, nil, nil)
                    }
                }
            }
            guard major == GSS_S_COMPLETE || major == Self.continueNeeded else {
                throw Self.failure("a ticket for \(target)", major, minor)
            }
            return (Self.bytes(output), major == GSS_S_COMPLETE)
        }
    }

    func unwrap(_ message: [UInt8]) async throws -> [UInt8] {
        try await run { [self] in
            var minor: OM_uint32 = 0
            var output = gss_buffer_desc()
            defer { gss_release_buffer(&minor, &output) }
            guard let context else { throw DatabaseError.failed("Kerberos: no security context.") }
            var bytes = message
            let major = bytes.withUnsafeMutableBytes { raw -> OM_uint32 in
                var desc = gss_buffer_desc(length: raw.count, value: raw.baseAddress)
                return gss_unwrap(&minor, context, &desc, &output, nil, nil)
            }
            guard major == GSS_S_COMPLETE else { throw Self.failure("the broker's security-layer offer", major, minor) }
            return Self.bytes(output)
        }
    }

    func wrap(_ message: [UInt8]) async throws -> [UInt8] {
        try await run { [self] in
            var minor: OM_uint32 = 0
            var output = gss_buffer_desc()
            defer { gss_release_buffer(&minor, &output) }
            guard let context else { throw DatabaseError.failed("Kerberos: no security context.") }
            var bytes = message
            let major = bytes.withUnsafeMutableBytes { raw -> OM_uint32 in
                var desc = gss_buffer_desc(length: raw.count, value: raw.baseAddress)
                return gss_wrap(&minor, context, 0, gss_qop_t(GSS_C_QOP_DEFAULT), &desc, nil, &output)
            }
            guard major == GSS_S_COMPLETE else { throw Self.failure("the answer to the broker's offer", major, minor) }
            return Self.bytes(output)
        }
    }

    func release() {
        Self.queue.async { [self] in
            var minor: OM_uint32 = 0
            if context != nil { gss_delete_sec_context(&minor, &context, nil) }
            if name != nil { gss_release_name(&minor, &name) }
            if credential != nil { gss_release_cred(&minor, &credential) }
        }
    }

    private func run<T: Sendable>(_ body: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<T, Error>) in
            Self.queue.async { continuation.resume(with: Result { try body() }) }
        }
    }

    private static func bytes(_ buffer: gss_buffer_desc) -> [UInt8] {
        guard let value = buffer.value, buffer.length > 0 else { return [] }
        return Array(UnsafeRawBufferPointer(start: value, count: buffer.length))
    }

    /// GSS's failure in plain words; no ticket says to run kinit.
    private static func failure(_ doing: String, _ major: OM_uint32, _ minor: OM_uint32, noTicket: Bool = false) -> DatabaseError {
        let routine = major & 0x00FF_0000
        let said = [status(major, type: GSS_C_GSS_CODE), status(minor, type: GSS_C_MECH_CODE)]
            .compactMap { $0 }.filter { !$0.isEmpty && !$0.hasPrefix("unknown mech-code 0") }.joined(separator: ": ")
        if noTicket || routine == GSS_S_NO_CRED || routine == GSS_S_CREDENTIALS_EXPIRED {
            let whose = doing.hasPrefix("a ticket for ") ? " for \(doing.dropFirst("a ticket for ".count))" : ""
            return .failed("Kerberos: no valid ticket\(whose) on this Mac — run kinit in a terminal, then connect again. (\(said))")
        }
        return .failed("Kerberos couldn't get \(doing)\(said.isEmpty ? "." : " — \(said)")")
    }

    private static func status(_ code: OM_uint32, type: Int32) -> String? {
        guard code != 0 else { return nil }
        var minor: OM_uint32 = 0
        var context: OM_uint32 = 0
        var words: [String] = []
        repeat {
            var buffer = gss_buffer_desc()
            let major = gss_display_status(&minor, code, type, nil, &context, &buffer)
            if major == GSS_S_COMPLETE, let value = buffer.value {
                words.append(String(decoding: UnsafeRawBufferPointer(start: value, count: buffer.length), as: UTF8.self))
            }
            gss_release_buffer(&minor, &buffer)
            if major != GSS_S_COMPLETE { break }
        } while context != 0 && words.count < 4
        return words.joined(separator: "; ")
    }
}
