// Only fetched with (`zig build --fetch`), never built: Ghostty gives a
// dependent its library without the C++ archives it needs, so build.rs runs
// Ghostty's own build in the source fetched here.
pub fn build(_: *@import("std").Build) void {}
