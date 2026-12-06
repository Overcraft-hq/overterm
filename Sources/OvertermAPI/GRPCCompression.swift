import Foundation

/// A compressed gRPC message read back (API-G10): gzip, the one encoding
/// Overterm says it accepts (`grpc-accept-encoding: gzip`). Pure — the
/// gzip wrapper read here (RFC 1952), its DEFLATE stream by the system's
/// Compression (`NSData.decompressed(using: .zlib)`, raw DEFLATE).
package enum GRPCCompression {
    /// What a call says it takes back.
    package static let accepted = "gzip"
    /// The most a message may grow to: a small message that unpacks to
    /// gigabytes is refused before it is unpacked.
    package static let maxSize = 64 << 20

    package struct Problem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    /// A message the server compressed with `encoding` (its `grpc-encoding`
    /// header), unpacked.
    package static func decompress(_ data: Data, encoding: String?) throws -> Data {
        let name = (encoding ?? "").trimmingCharacters(in: .whitespaces).lowercased()
        guard name == "gzip" else {
            throw Problem(
                message: name.isEmpty || name == "identity"
                    ? "The server marked a message compressed without saying how."
                    : "The server compressed a message with \(name), which Overterm doesn't read — only gzip.")
        }
        return try gunzip(data)
    }

    /// A gzip member's contents: the header (and its optional fields)
    /// skipped, the DEFLATE stream unpacked, its length checked against
    /// the trailer's.
    package static func gunzip(_ data: Data) throws -> Data {
        let bytes = [UInt8](data)
        let bad = Problem(message: "The server's gzip message can't be read.")
        guard bytes.count >= 18, bytes[0] == 0x1F, bytes[1] == 0x8B, bytes[2] == 8 else { throw bad }
        let flags = bytes[3]
        var index = 10
        if flags & 0x04 != 0 {
            guard index + 2 <= bytes.count else { throw bad }
            index += 2 + Int(bytes[index]) + Int(bytes[index + 1]) << 8
        }
        for flag: UInt8 in [0x08, 0x10] where flags & flag != 0 {
            while index < bytes.count, bytes[index] != 0 { index += 1 }
            index += 1
        }
        if flags & 0x02 != 0 { index += 2 }
        guard index <= bytes.count - 8 else { throw bad }
        let trailer = bytes.count - 4
        let size = Int(bytes[trailer]) | Int(bytes[trailer + 1]) << 8 | Int(bytes[trailer + 2]) << 16 | Int(bytes[trailer + 3]) << 24
        guard size <= maxSize else {
            throw Problem(message: "The server's message unpacks to \(APIResponse.formatSize(size)), more than Overterm reads (\(APIResponse.formatSize(maxSize))).")
        }
        let stream = Data(bytes[index..<(bytes.count - 8)])
        if size == 0, stream.count <= 2 { return Data() }
        guard let unpacked = try? (stream as NSData).decompressed(using: .zlib) as Data else { throw bad }
        guard unpacked.count == size else { throw bad }
        return unpacked
    }
}
