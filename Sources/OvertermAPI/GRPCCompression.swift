import Compression
import Foundation

/// A compressed gRPC message read back (API-G10): gzip, the one encoding
/// Overterm says it accepts (`grpc-accept-encoding: gzip`). Pure — the
/// gzip wrapper read here (RFC 1952), its DEFLATE stream by the system's
/// Compression (`compression_stream`, raw DEFLATE), streamed to the cap.
package enum GRPCCompression {
    /// What a call says it takes back.
    package static let accepted = "gzip"
    /// The most a message may grow to: a small message that unpacks to
    /// gigabytes is refused once it passes this, never unpacked whole.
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
    /// skipped, the DEFLATE stream unpacked a piece at a time — stopped
    /// past `limit` whatever the trailer claims, since a server writes the
    /// trailer too —, then its length checked against the trailer's.
    package static func gunzip(_ data: Data, limit: Int = maxSize) throws -> Data {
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
        let size = UInt32(bytes[trailer]) | UInt32(bytes[trailer + 1]) << 8 | UInt32(bytes[trailer + 2]) << 16 | UInt32(bytes[trailer + 3]) << 24
        let stream = Data(bytes[index..<(bytes.count - 8)])
        if size == 0, stream.count <= 2 { return Data() }
        guard let unpacked = try inflate(stream, limit: limit) else { throw bad }
        // ISIZE is the length modulo 2^32.
        guard UInt32(truncatingIfNeeded: unpacked.count) == size else { throw bad }
        return unpacked
    }

    /// Raw DEFLATE unpacked through Compression's stream, 64 KB at a time;
    /// nil when it can't be read, `Problem` once it grows past `limit`.
    private static func inflate(_ stream: Data, limit: Int) throws -> Data? {
        let capacity = 64 << 10
        let destination = UnsafeMutablePointer<UInt8>.allocate(capacity: capacity)
        defer { destination.deallocate() }
        let state = UnsafeMutablePointer<compression_stream>.allocate(capacity: 1)
        defer { state.deallocate() }
        guard compression_stream_init(state, COMPRESSION_STREAM_DECODE, COMPRESSION_ZLIB) == COMPRESSION_STATUS_OK else { return nil }
        defer { compression_stream_destroy(state) }
        return try stream.withUnsafeBytes { (raw: UnsafeRawBufferPointer) -> Data? in
            guard let source = raw.bindMemory(to: UInt8.self).baseAddress else { return nil }
            state.pointee.src_ptr = source
            state.pointee.src_size = raw.count
            var output = Data()
            while true {
                state.pointee.dst_ptr = destination
                state.pointee.dst_size = capacity
                let before = state.pointee.src_size
                let status = compression_stream_process(state, Int32(COMPRESSION_STREAM_FINALIZE.rawValue))
                let produced = capacity - state.pointee.dst_size
                guard output.count + produced <= limit else {
                    throw Problem(message: "The server's message unpacks to more than Overterm reads (\(APIResponse.formatSize(limit))).")
                }
                output.append(destination, count: produced)
                if status == COMPRESSION_STATUS_END { return output }
                guard status == COMPRESSION_STATUS_OK else { return nil }
                // Nothing read and nothing made: a stream cut short.
                if produced == 0, state.pointee.src_size == before { return nil }
            }
        }
    }
}
