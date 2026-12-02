import CoreGraphics
import Foundation
import simd

/// A triangle mesh to show: positions and normals per vertex (metres, at the
/// size the model has at scale 1), three vertex numbers per triangle, and
/// its colour: one tint, or a picture with texture coordinates.
public struct ArrrMesh: @unchecked Sendable {
    public var positions: [SIMD3<Float>]
    public var normals: [SIMD3<Float>]
    public var indices: [UInt32]
    /// one per vertex, with `baseColor`
    public var uvs: [SIMD2<Float>]?
    public var baseColor: CGImage?
    /// red, green, blue (0...1) without a picture
    public var tint: SIMD3<Float>
    public var roughness: Float

    public init(positions: [SIMD3<Float>], normals: [SIMD3<Float>], indices: [UInt32], uvs: [SIMD2<Float>]? = nil,
                baseColor: CGImage? = nil, tint: SIMD3<Float> = SIMD3(0.8, 0.8, 0.8), roughness: Float = 0.5) {
        self.positions = positions
        self.normals = normals
        self.indices = indices
        self.uvs = uvs
        self.baseColor = baseColor
        self.tint = tint
        self.roughness = roughness
    }
}

/// What to show: a model file (USDZ, Reality) or a mesh.
public enum ArrrSource: Sendable {
    case file(URL)
    case mesh(ArrrMesh)
}

/// The scanned room around the model, in the model's own coordinates (those
/// of `ArrrMesh.positions`, or of the file's model): 9 numbers per triangle
/// (three corners x, y, z), and how far the model should stay away from
/// them, in the same units.
public struct ArrrRoom: Sendable {
    public let triangles: [Float]
    public let margin: Float

    public var triangleCount: Int { triangles.count / 9 }
}

/// The view's texts, for the app to translate.
public struct ArrrLabels: Sendable {
    public var close = "Close"
    public var scan = "Move the device slowly so it can see the surfaces around you, then tap where the object should stand."
    public var noSurface = "No surface found there."
    public var fit = "Fit to the free space"
    public var shape = "Shape around what is there"
    public var shaping = "Shaping around what is there…"
    public var roomPicture = "Camera picture as background"
    public var pictureTaken = "The camera's picture is now the background."
    public var needsDevice = "AR needs a real device."
    public var madeSmaller: @Sendable (Int) -> String = { "Made smaller to fit: \($0) cm" }

    public init() {}
}
