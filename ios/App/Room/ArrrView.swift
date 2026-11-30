import SwiftUI

/// The model in the room: the camera's picture with the model placed where
/// the user taps. Any model works: a file (USDZ) or a mesh; the app's own is the traced fractal (Sculpture.swift).
public struct ArrrView: View {
    private let source: ArrrSource
    private let size: Float
    private let reshape: (@Sendable (ArrrRoom) async throws -> ArrrMesh)?
    private let onRoomPicture: ((Data) -> Void)?
    private let labels: ArrrLabels
    private let onClose: () -> Void

    /// - Parameters:
    ///   - source: the model.
    ///   - size: how long its largest side is at first, in metres.
    ///   - reshape: for a model the app can rebuild: the room around it,
    ///     answered with the model shaped around the room (it must lie in
    ///     the same coordinates). Offered on devices with LiDAR.
    ///   - onRoomPicture: takes the camera's picture of the room (JPEG).
    public init(source: ArrrSource, size: Float,
                reshape: (@Sendable (ArrrRoom) async throws -> ArrrMesh)? = nil,
                onRoomPicture: ((Data) -> Void)? = nil,
                labels: ArrrLabels = ArrrLabels(),
                onClose: @escaping () -> Void) {
        self.source = source
        self.size = size
        self.reshape = reshape
        self.onRoomPicture = onRoomPicture
        self.labels = labels
        self.onClose = onClose
    }

    public var body: some View {
        #if targetEnvironment(simulator)
        VStack(spacing: 16) {
            Text(labels.needsDevice)
            Button(labels.close, action: onClose).buttonStyle(.borderedProminent)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.black)
        .foregroundStyle(.white)
        #else
        RoomScreen(source: source, size: size, reshape: reshape, onRoomPicture: onRoomPicture, labels: labels, onClose: onClose)
        #endif
    }
}
