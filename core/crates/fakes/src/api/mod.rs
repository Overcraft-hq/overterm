//! The API client's servers (#176): the Swift scenarios have an echo server,
//! gRPC with reflection, and MCP over stdio and Streamable HTTP
//! (`Sources/OvertermE2E/E2E*Server.swift`). The API client's tests start
//! servers of their own today (`overterm-api-script`'s `tests/`); what more its
//! scenarios need goes here.
