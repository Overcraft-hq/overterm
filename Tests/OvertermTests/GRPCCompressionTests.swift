import XCTest

@testable import OvertermAPI

/// API-G10: a gzip-compressed message is read; any other encoding is named.
final class GRPCCompressionTests: XCTestCase {
    /// `payload` as a gzip member: a header (with a file name when asked),
    /// raw DEFLATE, a CRC left zero (not checked) and the length.
    private func gzip(_ payload: Data, named name: String? = nil) throws -> Data {
        var bytes: [UInt8] = [0x1F, 0x8B, 8, name == nil ? 0 : 0x08, 0, 0, 0, 0, 0, 0xFF]
        if let name { bytes += Array(name.utf8) + [0] }
        bytes += [UInt8](try (payload as NSData).compressed(using: .zlib) as Data)
        let size = UInt32(payload.count)
        bytes += [0, 0, 0, 0, UInt8(size & 0xFF), UInt8(size >> 8 & 0xFF), UInt8(size >> 16 & 0xFF), UInt8(size >> 24 & 0xFF)]
        return Data(bytes)
    }

    func testAGzipMessageIsUnpacked() throws {
        let message = Data(String(repeating: "order 42 shipped; ", count: 200).utf8)
        XCTAssertEqual(try GRPCCompression.decompress(try gzip(message), encoding: "gzip"), message)
        XCTAssertEqual(try GRPCCompression.gunzip(try gzip(message, named: "message.bin")), message, "its optional name skipped")
    }

    func testAnotherEncodingOrABrokenOneIsSaid() throws {
        XCTAssertThrowsError(try GRPCCompression.decompress(Data([1, 2, 3]), encoding: "snappy")) { error in
            XCTAssertEqual(error.localizedDescription, "The server compressed a message with snappy, which Overterm doesn't read — only gzip.")
        }
        XCTAssertThrowsError(try GRPCCompression.decompress(Data(repeating: 0, count: 30), encoding: "gzip"))
        var lying = try gzip(Data("short".utf8))
        lying[lying.count - 4] = 9
        XCTAssertThrowsError(try GRPCCompression.gunzip(lying), "a length that doesn't match")
    }
}
