import Foundation

/// The files a model names beside itself — an OBJ's materials and pictures,
/// a glTF's buffers — read only from its own folder: a relative path, no
/// `..`, and no link leading out of it. A model comes from anywhere; what it
/// names is not a reason to read `/etc` or somebody's keys.
package struct SiblingFiles: Sendable {
    /// The model's folder, its links resolved; nil for a model with none
    /// (bytes out of a bucket).
    let folder: String?

    package init(of file: URL?) {
        folder = file.flatMap { Self.real($0.path) }.map { ($0 as NSString).deletingLastPathComponent }
    }

    /// Every link resolved, as the kernel does it: Foundation leaves
    /// `/private` off, and the sandbox compares whole paths. nil when nothing
    /// is there.
    package static func real(_ path: String) -> String? {
        guard let found = realpath(path, nil) else { return nil }
        defer { free(found) }
        return String(cString: found)
    }

    package enum Refusal: Error, Equatable {
        case outside, missing, tooLarge
    }

    /// What `name` is on disk, when it may be read.
    package func path(_ name: String) throws(Refusal) -> String {
        guard let folder else { throw .missing }
        let name = name.replacingOccurrences(of: "\\", with: "/", options: .literal)
        let parts = name.split(separator: "/", omittingEmptySubsequences: true)
        guard !name.hasPrefix("/"), !name.hasPrefix("~"), !parts.isEmpty, !parts.contains(".."), !name.contains("\0"), !name.contains("://") else { throw .outside }
        guard let resolved = Self.real(folder + "/" + parts.joined(separator: "/")) else { throw .missing }
        guard resolved.hasPrefix(folder.hasSuffix("/") ? folder : folder + "/") else { throw .outside }
        return resolved
    }

    package func read(_ name: String, atMost limit: Int64) throws(Refusal) -> Data {
        let path = try path(name)
        // O_NOFOLLOW: a link put there since it was resolved isn't followed.
        let descriptor = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard descriptor >= 0 else { throw .missing }
        let handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
        var info = stat()
        guard fstat(descriptor, &info) == 0, info.st_mode & S_IFMT == S_IFREG else { throw .missing }
        guard info.st_size <= limit else { throw .tooLarge }
        do { return try handle.read(upToCount: Int(limit)) ?? Data() } catch { throw .missing }
    }
}

/// Turns a picture's bytes into pixels: ImageIO's in the helper, nothing in
/// a test that has none.
package typealias ModelPictureDecoder = (Data, _ longestSide: Int) -> Model3D.Texture?

/// The pictures a model lays over its surfaces, each read once.
struct PictureShelf {
    let limits: ModelLimits
    let decode: ModelPictureDecoder?
    private(set) var textures: [Model3D.Texture] = []
    private var known: [String: Int?] = [:]
    private var bytes = 0

    init(limits: ModelLimits, decode: ModelPictureDecoder?) {
        self.limits = limits
        self.decode = decode
    }

    /// The picture's number in `textures`; nil when it can't be had.
    mutating func add(_ key: String, _ read: () -> Data?) -> Int? {
        if let found = known[key] { return found }
        var index: Int?
        if textures.count < limits.textures, let decode, let data = read(), let texture = decode(data, limits.texturePixels),
            texture.width > 0, texture.height > 0, texture.rgba.count == texture.width * texture.height * 4,
            bytes + texture.rgba.count <= limits.textureBytes
        {
            bytes += texture.rgba.count
            index = textures.count
            textures.append(texture)
        }
        known[key] = index
        return index
    }
}
