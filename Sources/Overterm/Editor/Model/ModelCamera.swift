import Foundation
import OvertermModelKit
import simd

/// Where a 3D preview is looked at from: around a point, up staying up. Pure.
/// The scene it looks at has Z up, whichever axis the file's is
/// (`ModelScene.stand`).
package struct ModelCamera: Equatable, Sendable {
    package enum View: String, CaseIterable, Sendable {
        case isometric, front, top, right

        package var title: String { rawValue.capitalized }
        package var key: String {
            switch self {
            case .isometric: "0"
            case .front: "1"
            case .top: "2"
            case .right: "3"
            }
        }
    }

    /// Radians: around the up axis, 0 from the front; and up from the ground.
    package var turn: Float = .pi / 4
    package var rise: Float = Self.isometricRise
    package var target = SIMD3<Float>(repeating: 0)
    /// Half of what the view shows from top to bottom at the target.
    package var half: Float = 1
    package var isOrthographic = false

    package static let isometricRise = asin(1 / Float(3).squareRoot())
    /// Up to down, in perspective: long enough to look like a photograph of a part.
    static let angle: Float = 30 * .pi / 180

    package init() {}

    package var distance: Float { half / tan(Self.angle / 2) }

    /// The camera's axes: to its right, up, and towards whoever looks.
    package var axes: (right: SIMD3<Float>, up: SIMD3<Float>, back: SIMD3<Float>) {
        let back = SIMD3(sin(turn) * cos(rise), -cos(turn) * cos(rise), sin(rise))
        let right = SIMD3(cos(turn), sin(turn), 0)
        return (right, cross(back, right), back)
    }

    package var eye: SIMD3<Float> { target + axes.back * distance }

    package mutating func look(from view: View) {
        switch view {
        case .isometric: (turn, rise) = (.pi / 4, Self.isometricRise)
        case .front: (turn, rise) = (0, 0)
        case .top: (turn, rise) = (0, .pi / 2)
        case .right: (turn, rise) = (.pi / 2, 0)
        }
    }

    /// Which standard view this is, if one.
    package var standardView: View? {
        View.allCases.first {
            var other = self
            other.look(from: $0)
            return abs(other.rise - rise) < 0.002 && (abs(sin(other.turn - turn)) < 0.002 && cos(other.turn - turn) > 0)
        }
    }

    /// By a drag, in points: a view's width is half way round.
    package mutating func orbit(_ x: Float, _ y: Float, height: Float) {
        guard height > 0 else { return }
        turn = (turn - x / height * .pi).remainder(dividingBy: 2 * .pi)
        rise = min(max(rise + y / height * .pi, -.pi / 2), .pi / 2)
    }

    /// By a drag, in points: what is under the pointer stays under it.
    package mutating func pan(_ x: Float, _ y: Float, height: Float) {
        guard height > 0 else { return }
        let perPoint = 2 * half / height
        target -= (axes.right * x - axes.up * y) * perPoint
    }

    /// `factor` above 1 comes nearer; `at` stays where it is, from −1 to 1
    /// across the height, the middle 0.
    package mutating func zoom(_ factor: Float, at point: SIMD2<Float> = .zero, within radius: Float) {
        guard factor.isFinite, factor > 0, radius > 0 else { return }
        let new = min(max(half / factor, radius * 1e-4), radius * 20)
        target += (axes.right * point.x + axes.up * point.y) * (half - new)
        half = new
    }

    /// So all of `bounds` shows, from where it is looked at now.
    package mutating func fit(_ bounds: Model3D.Bounds, aspect: Float) {
        let (right, up, back) = axes
        let aspect = aspect.isFinite && aspect > 0 ? aspect : 1
        let corners = (0..<8).map { corner in
            SIMD3(
                corner & 1 == 0 ? bounds.min.x : bounds.max.x, corner & 2 == 0 ? bounds.min.y : bounds.max.y, corner & 4 == 0 ? bounds.min.z : bounds.max.z)
        }
        // Centred on what is seen, not on the box: a corner towards the eye
        // takes more room than one away from it.
        let across = corners.map { dot($0, right) }, above = corners.map { dot($0, up) }, near = corners.map { dot($0, back) }
        func middle(_ values: [Float]) -> Float { ((values.min() ?? 0) + (values.max() ?? 0)) / 2 }
        let center = SIMD3(middle(across), middle(above), middle(near))
        target = right * center.x + up * center.y + back * center.z
        let slope = tan(Self.angle / 2)
        var need: Float = 0
        for index in corners.indices {
            let x = abs(across[index] - center.x) / aspect, y = abs(above[index] - center.y)
            let towards = isOrthographic ? 0 : (near[index] - center.z) * slope
            need = max(need, max(x, y) + towards)
        }
        half = max(need * 1.12, .leastNormalMagnitude * 1e6)
        if half < 1e-20 { half = 1 }
    }

    /// The scene into the GPU's clip space, `radius` around `center` between
    /// its two planes.
    package func matrix(aspect: Float, center: SIMD3<Float>, radius: Float) -> simd_float4x4 {
        let (right, up, back) = axes
        let eye = self.eye
        let view = simd_float4x4(
            SIMD4(right.x, up.x, back.x, 0), SIMD4(right.y, up.y, back.y, 0), SIMD4(right.z, up.z, back.z, 0),
            SIMD4(-dot(right, eye), -dot(up, eye), -dot(back, eye), 1))
        let away = dot(eye - center, back)
        let far = max(away + radius, distance * 0.01)
        if isOrthographic {
            let near = away - radius
            let depth = max(far - near, .leastNormalMagnitude * 1e6)
            let projection = simd_float4x4(
                SIMD4(1 / (half * aspect), 0, 0, 0), SIMD4(0, 1 / half, 0, 0), SIMD4(0, 0, -1 / depth, 0), SIMD4(0, 0, -near / depth, 1))
            return projection * view
        }
        // Inside the part the near plane still comes before what is looked at.
        let near = max(away - radius, min(distance * 0.02, far * 0.5), far * 1e-5)
        let scale = 1 / tan(Self.angle / 2)
        let projection = simd_float4x4(
            SIMD4(scale / aspect, 0, 0, 0), SIMD4(0, scale, 0, 0), SIMD4(0, 0, far / (near - far), -1), SIMD4(0, 0, near * far / (near - far), 0))
        return projection * view
    }

    /// In words, for VoiceOver.
    package var words: String { standardView.map { $0 == .isometric ? "seen from a corner" : "seen from the \($0.rawValue)" } ?? "seen at an angle" }
}

/// The ground's lines: 1, 2 or 5 of the file's units, or ten times or a
/// tenth of that, about ten across the part. Pure.
package enum ModelGrid {
    package static func step(for size: Float) -> Float {
        guard size.isFinite, size > 0 else { return 1 }
        let rough = size / 10
        let power = pow(10, floor(log10(rough)))
        let first = rough / power
        return (first < 1.5 ? 1 : first < 3.5 ? 2 : first < 7.5 ? 5 : 10) * power
    }
}
