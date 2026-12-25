import Foundation

/// The formats read by code of ours, all of them but CAD's and USD's, from a
/// file's bytes.
package enum ModelReader {
    package static func read(
        _ data: Data, format: ModelFormat, siblings: SiblingFiles = SiblingFiles(of: nil), limits: ModelLimits = .standard, picture: ModelPictureDecoder? = nil
    ) throws -> Model3D {
        guard !data.isEmpty else { throw ModelError("This file is empty.") }
        switch format {
        case .stl: return try data.withUnsafeBytes { try STLReader.read($0, limits: limits) }
        case .obj: return try data.withUnsafeBytes { try OBJReader.read($0, siblings: siblings, limits: limits, picture: picture) }
        case .ply: return try data.withUnsafeBytes { try PLYReader.read($0, limits: limits) }
        case .threeMF: return try ThreeMFReader.read(data, limits: limits)
        case .gltf, .glb: return try GLTFReader.read(data, siblings: siblings, limits: limits, picture: picture)
        case .step, .iges, .brep, .usd: throw ModelError("\(format.name) files are read by the 3D reader's own parts.")
        }
    }
}
