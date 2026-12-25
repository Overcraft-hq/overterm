import NIOCore
import NIOPosix
import XCTest

@testable import OvertermDatabase

/// A connection marked read-only is kept so by the server alone: one that
/// refuses isn't opened.
final class ReadOnlySessionTests: XCTestCase {
    /// As much of Postgres as a sign-in needs.
    private final class Server: ChannelInboundHandler, @unchecked Sendable {
        typealias InboundIn = ByteBuffer
        typealias OutboundOut = ByteBuffer
        let refuses: Bool
        private var started = false

        init(refuses: Bool) { self.refuses = refuses }

        /// Never a test that waits for ever.
        func channelActive(context: ChannelHandlerContext) {
            let channel = context.channel
            context.eventLoop.scheduleTask(in: .seconds(10)) { channel.close(promise: nil) }
        }

        func channelRead(context: ChannelHandlerContext, data: NIOAny) {
            var read = unwrapInboundIn(data)
            var out = context.channel.allocator.buffer(capacity: 128)
            func message(_ type: String, _ body: [UInt8]) {
                out.writeString(type)
                out.writeInteger(Int32(body.count + 4))
                out.writeBytes(body)
            }
            if !started {
                started = true
                message("R", [0, 0, 0, 0])
                message("K", [0, 0, 0, 1, 0, 0, 0, 2])
                message("Z", Array("I".utf8))
            } else {
                let text = read.readString(length: read.readableBytes) ?? ""
                // Parse, bind and execute come together, whatever the query.
                guard text.hasPrefix("P") else { return }
                if refuses, text.contains("READ ONLY") {
                    message("E", Array("SERROR\0VERROR\0C0A000\0Mnot supported here\0\0".utf8))
                } else {
                    message("1", [])
                    message("t", [0, 0])
                    message("n", [])
                    message("2", [])
                    message("C", Array("SET\0".utf8))
                }
                message("Z", Array("I".utf8))
            }
            context.writeAndFlush(wrapOutboundOut(out), promise: nil)
        }
    }

    private func open(readOnly: Bool, refuses: Bool) async throws {
        let server = try await ServerBootstrap(group: MultiThreadedEventLoopGroup.singleton)
            .childChannelInitializer { $0.pipeline.addHandler(Server(refuses: refuses)) }
            .bind(host: "127.0.0.1", port: 0).get()
        var connection = DatabaseConnection(name: "shop", kind: .postgres)
        connection.host = "127.0.0.1"
        connection.port = server.localAddress?.port
        connection.user = "me"
        connection.sslMode = .disable
        connection.readOnly = readOnly
        let driver = PostgresDriver(connection, password: nil)
        do { try await driver.connect() } catch {
            try? await server.close()
            throw error
        }
        await driver.close()
        try? await server.close()
    }

    func testAServerThatRefusesReadOnlyIsNotConnectedTo() async throws {
        do {
            try await open(readOnly: true, refuses: true)
            XCTFail("opened, able to write")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("marked read-only"), error.localizedDescription)
            XCTAssertTrue(error.localizedDescription.contains("not supported here"), "the server's words: \(error.localizedDescription)")
        }
    }

    func testAServerThatTakesItIsConnectedTo() async throws {
        try await open(readOnly: true, refuses: false)
        try await open(readOnly: false, refuses: true)
    }

    func testAnAgentAccessNotKnownIsClosed() throws {
        let saved = try JSONEncoder().encode(DatabaseConnection(name: "shop", kind: .postgres))
        var object = try XCTUnwrap(JSONSerialization.jsonObject(with: saved) as? [String: Any])
        object["agentAccess"] = "someday"
        XCTAssertEqual(try JSONDecoder().decode(DatabaseConnection.self, from: JSONSerialization.data(withJSONObject: object)).effectiveAgentAccess, .off)
        object["agentAccess"] = nil
        XCTAssertNil(try JSONDecoder().decode(DatabaseConnection.self, from: JSONSerialization.data(withJSONObject: object)).agentAccess)
    }
}
