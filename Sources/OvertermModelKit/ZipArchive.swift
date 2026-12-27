import Compression
import Foundation

/// The files in a zip, as its directory lists them, each taken out only when
/// asked for and never past a cap counted as the bytes come: a zip's own word
/// on how large a file is isn't believed.
package final class ZipArchive {
    private struct Entry {
        var method: UInt16
        var flags: UInt16
        var packed: Int
        var offset: Int
    }

    private let data: Data
    private var entries: [String: Entry] = [:]
    /// Every file's bytes so far.
    private var taken = 0
    private let limits: ModelLimits

    package init(_ data: Data, limits: ModelLimits = .standard) throws {
        self.data = data
        self.limits = limits
        entries = try data.withUnsafeBytes { try Self.directory($0, limits) }
    }

    package var names: [String] { Array(entries.keys) }

    private static let damaged = ModelError("This 3MF file is damaged: it isn't a whole zip.")

    private static func directory(_ bytes: UnsafeRawBufferPointer, _ limits: ModelLimits) throws -> [String: Entry] {
        // Its end: a record of 22 bytes and a comment of at most 65,535.
        guard bytes.count >= 22 else { throw damaged }
        var end: Int?
        var at = bytes.count - 22
        while at >= max(0, bytes.count - 22 - 65_535) {
            if bytes[at] == 0x50, bytes[at + 1] == 0x4B, bytes[at + 2] == 5, bytes[at + 3] == 6 {
                end = at
                break
            }
            at -= 1
        }
        guard let end else { throw damaged }
        var tail = ByteReader(bytes, from: end + 10)
        guard let count16 = tail.integer(UInt16.self), let _ = tail.integer(UInt32.self), let start32 = tail.integer(UInt32.self) else { throw damaged }
        var count = Int(count16)
        var start = Int(start32)
        // Zip64: its locator just before, naming the record with the real numbers.
        if count16 == .max || start32 == .max, end >= 20 {
            var locator = ByteReader(bytes, from: end - 20)
            if locator.integer(UInt32.self) == 0x0706_4B50, locator.skip(4), let at = locator.integer(UInt64.self), at < UInt64(bytes.count) {
                var record = ByteReader(bytes, from: Int(at))
                guard record.integer(UInt32.self) == 0x0606_4B50, record.skip(28), let entries = record.integer(UInt64.self), record.skip(8),
                    let offset = record.integer(UInt64.self), entries <= UInt64(limits.zipEntries), offset <= UInt64(bytes.count)
                else { throw damaged }
                count = Int(entries)
                start = Int(offset)
            }
        }
        guard count <= limits.zipEntries else { throw ModelError("This 3MF file holds too many files to read: more than \(ModelLimits.grouped(limits.zipEntries)).") }
        guard start <= bytes.count else { throw damaged }
        var reader = ByteReader(bytes, from: start)
        var out: [String: Entry] = [:]
        for _ in 0..<count {
            guard reader.integer(UInt32.self) == 0x0201_4B50, reader.skip(4), let flags = reader.integer(UInt16.self), let method = reader.integer(UInt16.self),
                reader.skip(8), let packed32 = reader.integer(UInt32.self), let whole32 = reader.integer(UInt32.self), let nameLength = reader.integer(UInt16.self),
                let extraLength = reader.integer(UInt16.self), let commentLength = reader.integer(UInt16.self), reader.skip(8),
                let offset32 = reader.integer(UInt32.self), reader.remaining >= Int(nameLength) + Int(extraLength) + Int(commentLength)
            else { throw damaged }
            let name = String(decoding: bytes[reader.offset..<(reader.offset + Int(nameLength))], as: UTF8.self)
            _ = reader.skip(Int(nameLength))
            var packed = UInt64(packed32)
            var offset = UInt64(offset32)
            var extra = ByteReader(bytes, from: reader.offset, to: reader.offset + Int(extraLength))
            while let id = extra.integer(UInt16.self), let size = extra.integer(UInt16.self) {
                if id == 1 {
                    if whole32 == .max { _ = extra.integer(UInt64.self) }
                    if packed32 == .max { packed = extra.integer(UInt64.self) ?? packed }
                    if offset32 == .max { offset = extra.integer(UInt64.self) ?? offset }
                    break
                }
                guard extra.skip(Int(size)) else { break }
            }
            _ = reader.skip(Int(extraLength) + Int(commentLength))
            guard packed <= UInt64(bytes.count), offset < UInt64(bytes.count) else { throw damaged }
            out[normal(name)] = Entry(method: method, flags: flags, packed: Int(packed), offset: Int(offset))
        }
        return out
    }

    /// Part names start with a slash in 3MF and with none in the zip, and are
    /// the same in either case.
    private static func normal(_ name: String) -> String {
        name.replacingOccurrences(of: "\\", with: "/", options: .literal).drop { $0 == "/" }.lowercased()
    }

    package func contains(_ name: String) -> Bool { entries[Self.normal(name)] != nil }

    /// The file's bytes; nil when there is none of that name.
    package func file(_ name: String, atMost cap: Int = .max) throws -> Data? {
        guard let entry = entries[Self.normal(name)] else { return nil }
        guard entry.flags & 1 == 0 else { throw ModelError("This 3MF file is encrypted, so it can't be shown.") }
        let left = min(limits.unzippedBytes - taken, cap)
        let out = try data.withUnsafeBytes { bytes -> Data in
            var local = ByteReader(bytes, from: entry.offset)
            guard local.integer(UInt32.self) == 0x0403_4B50, local.skip(22), let name = local.integer(UInt16.self), let extra = local.integer(UInt16.self),
                local.skip(Int(name) + Int(extra)), local.remaining >= entry.packed
            else { throw Self.damaged }
            let packed = UnsafeRawBufferPointer(rebasing: bytes[local.offset..<(local.offset + entry.packed)])
            switch entry.method {
            case 0:
                guard packed.count <= left else { throw tooLarge }
                return Data(packed)
            case 8: return try inflate(packed, atMost: left)
            default: throw ModelError("This 3MF file is packed in a way that isn't read (method \(entry.method)).")
            }
        }
        taken += out.count
        return out
    }

    private var tooLarge: ModelError {
        ModelError("This 3MF file unpacks to more than \(ModelLimits.size(Int64(limits.unzippedBytes))), too much to show here.")
    }

    private func inflate(_ packed: UnsafeRawBufferPointer, atMost limit: Int) throws -> Data {
        guard let source = packed.bindMemory(to: UInt8.self).baseAddress else { return Data() }
        let chunk = 1 << 18
        let buffer = UnsafeMutablePointer<UInt8>.allocate(capacity: chunk)
        defer { buffer.deallocate() }
        var stream = compression_stream(dst_ptr: buffer, dst_size: chunk, src_ptr: source, src_size: packed.count, state: nil)
        guard compression_stream_init(&stream, COMPRESSION_STREAM_DECODE, COMPRESSION_ZLIB) == COMPRESSION_STATUS_OK else { throw Self.damaged }
        defer { compression_stream_destroy(&stream) }
        stream.src_ptr = source
        stream.src_size = packed.count
        var out = Data()
        while true {
            stream.dst_ptr = buffer
            stream.dst_size = chunk
            let status = compression_stream_process(&stream, Int32(COMPRESSION_STREAM_FINALIZE.rawValue))
            let made = chunk - stream.dst_size
            guard out.count + made <= limit else { throw tooLarge }
            out.append(buffer, count: made)
            if status == COMPRESSION_STATUS_END { return out }
            guard status == COMPRESSION_STATUS_OK, made > 0 else { throw Self.damaged }
        }
    }
}
