import NIOCore
import NIOHPACK
import NIOHTTP2
import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// gRPC's framing and the MCP client's pure pieces, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): a message's five-byte prefix,
/// an answer's DATA read back into messages (gzip too), the status in its
/// trailers, status names, addresses; MCP's declared capabilities and a
/// root as `roots/list` gives it. The MCP client's stdio framing is the
/// actor's own (`MCPClient.read`, private) and isn't reached here.
final class APIFramingAnswerTests: XCTestCase {
    static func hex(_ data: Data) -> String { data.map { String(format: "%02x", $0) }.joined() }
    static func bytes(_ hex: String) -> Data {
        var data = Data()
        var index = hex.startIndex
        while index < hex.endIndex {
            let next = hex.index(index, offsetBy: 2)
            data.append(UInt8(hex[index..<next], radix: 16)!)
            index = next
        }
        return data
    }

    func testMessagesFramed() {
        SharedAnswers.check(
            "api", "grpc-frame",
            ["", "08", "0a03416461", String(repeating: "ab", count: 300)].map { message in
                var buffer = GRPCConnection.frame(Self.bytes(message))
                return SharedAnswers.Case(["message": message], Self.hex(Data(buffer.readBytes(length: buffer.readableBytes) ?? [])))
            })
    }

    /// gzip of "hello", made by gzip(1).
    static let gzipHello = "1f8b0800000000000003cb48cdc9c9070086a6103605000000"

    nonisolated(unsafe) static let reads: [[String: Any]] = [
        ["encoding": NSNull(), "chunks": ["0000000002", "0801"]],
        ["encoding": NSNull(), "chunks": ["00000000020801000000000000"]],
        ["encoding": NSNull(), "chunks": ["00", "0000", "0001", "08", "00000000"]],
        ["encoding": "gzip", "chunks": ["0100000019" + gzipHello]],
        ["encoding": " GZIP ", "chunks": ["0100000019" + gzipHello]],
        ["encoding": NSNull(), "chunks": ["0100000001ff"]],
        ["encoding": "identity", "chunks": ["0100000001ff"]],
        ["encoding": "snappy", "chunks": ["0100000001ff"]],
        ["encoding": "gzip", "chunks": ["0100000003000102"]],
    ]

    func testAnswersReadBack() {
        var cases: [SharedAnswers.Case] = []
        for input in Self.reads {
            var reader = GRPCFrameReader()
            var headers: HPACKHeaders = [":status": "200", "content-type": "application/grpc"]
            if let encoding = input["encoding"] as? String { headers.add(name: "grpc-encoding", value: encoding) }
            var answer: [String: Any] = [:]
            do {
                _ = try reader.read(.headers(.init(headers: headers)))
                var messages: [String] = []
                for chunk in input["chunks"] as? [String] ?? [] {
                    let buffer = ByteBuffer(bytes: Self.bytes(chunk))
                    for step in try reader.read(.data(.init(data: .byteBuffer(buffer)))) {
                        if case .message(let data) = step { messages.append(Self.hex(data)) }
                    }
                }
                answer["messages"] = messages
            } catch {
                answer["error"] = error.localizedDescription
            }
            cases.append(SharedAnswers.Case(input, answer))
        }
        SharedAnswers.check("api", "grpc-read", cases)
    }

    func testStatusFromTrailers() {
        let trailers: [[[String]]] = [
            [["grpc-status", "0"]], [["grpc-status", "5"], ["grpc-message", "no%20such%20item"]], [], [["grpc-status", "x"]],
            [["grpc-message", "50%25 %E2%9C%93"]], [["grpc-status", "16"], ["grpc-message", "bad%zz"]], [["grpc-status", " 3"]],
        ]
        var cases: [SharedAnswers.Case] = []
        for fields in trailers {
            var reader = GRPCFrameReader()
            do {
                _ = try reader.read(.headers(.init(headers: [":status": "200"])))
                var block = HPACKHeaders()
                for field in fields { block.add(name: field[0], value: field[1]) }
                _ = try reader.read(.headers(.init(headers: block, endStream: true)))
                cases.append(
                    SharedAnswers.Case(
                        ["trailers": fields],
                        ["status": reader.reply.status, "message": reader.reply.statusMessage, "trailers": reader.reply.trailers.map { [$0.0, $0.1] }]))
            } catch {
                cases.append(SharedAnswers.Case(["trailers": fields], ["error": error.localizedDescription]))
            }
        }
        SharedAnswers.check("api", "grpc-status", cases)
    }

    func testStatusNames() {
        SharedAnswers.check("api", "grpc-status-names", [-1, 0, 4, 16, 17, 99].map { SharedAnswers.Case($0, GRPCConnection.statusName($0)) })
    }

    func testAddresses() {
        let addresses = [
            "grpc://localhost:50051", "grpcs://api.test", "api.test:8443/v1/", "127.0.0.1:9000", "[::1]:9000", "http://x.test", "", "  https://API.test//a/b/  ",
            "grpc://", "localhost", "LOCALHOST:1", "host:", "user@host", "grpc://grpcs://x", "x.test:99999",
        ]
        SharedAnswers.check(
            "api", "grpc-endpoint",
            addresses.map { address in
                SharedAnswers.Case(address, GRPCConnection.endpoint(address).map { [$0.host, $0.port, $0.tls, $0.prefix] as [Any] } ?? NSNull())
            })
    }

    func testMCPCapabilitiesAndRoots() {
        var cases: [SharedAnswers.Case] = []
        for raw in 0..<8 {
            let answers = MCPClient.Answers(rawValue: raw)
            let json = try? JSONSerialization.jsonObject(with: JSONEncoder().encode(MCPClient.capabilities(answers)))
            cases.append(SharedAnswers.Case(["piece": "capabilities", "roots": raw & 1 != 0, "sampling": raw & 2 != 0, "elicitation": raw & 4 != 0], json ?? NSNull()))
        }
        for (uri, name) in [("file:///a/b", "b"), ("file:///a", ""), ("file:///c", nil)] as [(String, String?)] {
            let json = try? JSONSerialization.jsonObject(with: JSONEncoder().encode(MCPClient.Root(uri: uri, name: name).json))
            cases.append(SharedAnswers.Case(["piece": "root", "uri": uri, "name": name.map { $0 as Any } ?? NSNull()], json ?? NSNull()))
        }
        for folder in ["/tmp/Some Folder", "/tmp/a/../b/", "/"] {
            let root = MCPClient.Root(folder: URL(fileURLWithPath: folder))
            cases.append(SharedAnswers.Case(["piece": "folder", "folder": folder], [root.uri, root.name.map { $0 as Any } ?? NSNull()] as [Any]))
        }
        SharedAnswers.check("api", "mcp-pieces-client", cases)
    }
}
