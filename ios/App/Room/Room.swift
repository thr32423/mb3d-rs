#if !targetEnvironment(simulator)
import ARKit
import CoreImage
import RealityKit
import SwiftUI
import UIKit

/// The AR session, the placed model and what the fingers do with it.
@MainActor
final class RoomController: NSObject, ObservableObject {
    @Published var status: String
    @Published var isPlaced = false
    @Published var fits = true {
        didSet { if fits != oldValue { place() } }
    }
    @Published var isBusy = false

    let hasLidar = ARWorldTrackingConfiguration.supportsSceneReconstruction(.mesh)
    let canReshape: Bool
    let canTakePicture: Bool

    private let source: ArrrSource
    private let size: Float
    private let reshape: (@Sendable (ArrrRoom) async throws -> ArrrMesh)?
    private let onRoomPicture: ((Data) -> Void)?
    private let labels: ArrrLabels

    private weak var view: ARView?
    /// holds the model, its shadow's catcher and the sun
    private let anchor = AnchorEntity(world: SIMD3<Float>(repeating: 0))
    /// moved, turned and scaled; holds the model
    private let holder = Entity()
    /// the surface the model stands on, unseen, catching its shadow (on
    /// devices without LiDAR the room has no surfaces of its own for it)
    private let catcher = ModelEntity(mesh: .generatePlane(width: 1, depth: 1),
                                      materials: [OcclusionMaterial(receivesDynamicLighting: true)])
    private var model: ModelEntity?
    /// the model's box in its own coordinates
    private var center = SIMD3<Float>(repeating: 0)
    private var extent = SIMD3<Float>(repeating: 1)
    /// the model's scale that makes its largest side `size` long
    private var unit: Float = 1
    /// the user's own factor on top (pinch)
    private var userScale: Float = 1
    private var yaw: Float = 0
    private var hit: (point: SIMD3<Float>, normal: SIMD3<Float>)?

    /// How far the model keeps away from the room when shaped around it
    /// (metres in the room).
    private let margin: Float = 0.02

    init(source: ArrrSource, size: Float, reshape: (@Sendable (ArrrRoom) async throws -> ArrrMesh)?,
         onRoomPicture: ((Data) -> Void)?, labels: ArrrLabels) {
        self.source = source
        self.size = max(size, 0.01)
        self.reshape = reshape
        self.onRoomPicture = onRoomPicture
        self.labels = labels
        self.status = labels.scan
        self.canReshape = reshape != nil && ARWorldTrackingConfiguration.supportsSceneReconstruction(.mesh)
        self.canTakePicture = onRoomPicture != nil
    }

    // MARK: the view and its session

    func makeView() -> ARView {
        let v = ARView(frame: .zero, cameraMode: .ar, automaticallyConfigureSession: false)
        let c = ARWorldTrackingConfiguration()
        c.planeDetection = [.horizontal, .vertical]
        // (the room's light on the model)
        c.environmentTexturing = .automatic
        if hasLidar {
            c.sceneReconstruction = .mesh
            // (real things hide the model)
            v.environment.sceneUnderstanding.options.insert(.occlusion)
            v.environment.sceneUnderstanding.options.insert(.receivesLighting)
        } else if ARWorldTrackingConfiguration.supportsFrameSemantics(.personSegmentationWithDepth) {
            c.frameSemantics.insert(.personSegmentationWithDepth)
        }
        v.session.run(c)
        // a sun from above, a little from the side: the model's shadow on
        // the floor and in its own folds, on top of the room's light
        let sun = DirectionalLight()
        sun.light.intensity = 1500
        sun.shadow = DirectionalLightComponent.Shadow(maximumDistance: 5, depthBias: 1)
        sun.look(at: .zero, from: SIMD3(0.5, 2, 0.7), relativeTo: nil)
        anchor.addChild(sun)
        v.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped(_:))))
        v.addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinched(_:))))
        v.addGestureRecognizer(UIRotationGestureRecognizer(target: self, action: #selector(turned(_:))))
        view = v
        do {
            try setModel(Self.entity(of: source))
        } catch {
            status = Self.text(of: error)
        }
        return v
    }

    /// A model entity of a source.
    private static func entity(of source: ArrrSource) throws -> ModelEntity {
        switch source {
        case .file(let url):
            return try Entity.loadModel(contentsOf: url)
        case .mesh(let m):
            var d = MeshDescriptor(name: "arrr")
            d.positions = MeshBuffers.Positions(m.positions)
            if m.normals.count == m.positions.count {
                d.normals = MeshBuffers.Normals(m.normals)
            }
            if let uv = m.uvs, uv.count == m.positions.count {
                d.textureCoordinates = MeshBuffers.TextureCoordinates(uv)
            }
            d.primitives = .triangles(m.indices)
            let mesh = try MeshResource.generate(from: [d])
            var mat = PhysicallyBasedMaterial()
            let tint = UIColor(red: CGFloat(m.tint.x), green: CGFloat(m.tint.y), blue: CGFloat(m.tint.z), alpha: 1)
            if let image = m.baseColor, m.uvs != nil,
               let texture = try? TextureResource.generate(from: image, options: .init(semantic: .color)) {
                mat.baseColor = .init(tint: .white, texture: .init(texture))
            } else {
                mat.baseColor = .init(tint: tint)
            }
            mat.roughness = .init(floatLiteral: m.roughness)
            mat.metallic = 0.0
            // (thin sheets show from both sides)
            mat.faceCulling = .none
            return ModelEntity(mesh: mesh, materials: [mat])
        }
    }

    /// The first model: its box, and its place in the holder (the box's
    /// centre at the holder's origin).
    private func setModel(_ e: ModelEntity) {
        let b = e.visualBounds(relativeTo: e)
        center = b.center
        extent = simd_max(b.extents, SIMD3(repeating: 1e-4))
        unit = size / max(extent.x, extent.y, extent.z)
        e.position = -center
        holder.addChild(e)
        model = e
    }

    /// An error in words (its own description where it has no localized one).
    private static func text(of error: Error) -> String {
        (error as? LocalizedError)?.errorDescription ?? "\(error)"
    }

    func pause() {
        view?.session.pause()
    }

    // MARK: placing

    @objc private func tapped(_ g: UITapGestureRecognizer) {
        guard let view, !isBusy, model != nil else { return }
        guard let r = view.raycast(from: g.location(in: view), allowing: .estimatedPlane, alignment: .any).first else {
            status = labels.noSurface
            return
        }
        let t = r.worldTransform
        let point = SIMD3(t.columns.3.x, t.columns.3.y, t.columns.3.z)
        var normal = simd_normalize(SIMD3(t.columns.1.x, t.columns.1.y, t.columns.1.z))
        // (the side of the surface the camera is on)
        if simd_dot(normal, view.cameraTransform.translation - point) < 0 {
            normal = -normal
        }
        hit = (point, normal)
        place()
    }

    @objc private func pinched(_ g: UIPinchGestureRecognizer) {
        guard isPlaced, !isBusy else { return }
        // (from the size it has now, fitted or not)
        userScale = min(max(holder.scale.x / unit * Float(g.scale), 0.05), 50)
        g.scale = 1
        // (the user's own size: no fitting any more)
        if fits { fits = false } else { place() }
    }

    @objc private func turned(_ g: UIRotationGestureRecognizer) {
        guard isPlaced, !isBusy else { return }
        yaw -= Float(g.rotation)
        g.rotation = 0
        place()
    }

    /// The model on the tapped surface: standing off it by half its
    /// extent, made smaller where the room leaves less space (LiDAR).
    private func place() {
        guard let view, let hit, model != nil else { return }
        if holder.parent == nil {
            anchor.addChild(holder)
            anchor.addChild(catcher)
            view.scene.addAnchor(anchor)
        }
        var s = unit * userScale
        var note = ""
        if fits, hasLidar {
            let free = freeScale(at: hit)
            if free < s {
                s = max(free, unit * 0.05)
                note = labels.madeSmaller(Int((max(extent.x, extent.y, extent.z) * s * 100).rounded()))
            }
        }
        let n = hit.normal
        let half = 0.5 * (abs(n.x) * extent.x + abs(n.y) * extent.y + abs(n.z) * extent.z) * s
        holder.scale = SIMD3(repeating: s)
        holder.orientation = simd_quatf(angle: yaw, axis: SIMD3(0, 1, 0))
        holder.position = hit.point + n * (half + 0.005)
        // (wide enough for the shadow of a sun from the side)
        catcher.scale = SIMD3(repeating: max(extent.x, extent.y, extent.z) * s * 4)
        catcher.orientation = simd_quatf(from: SIMD3(0, 1, 0), to: n)
        catcher.position = hit.point + n * 0.002
        isPlaced = true
        status = note
    }

    /// The largest scale of the holder at which the model touches nothing
    /// of the scanned room at the tapped place: the model as a cylinder
    /// standing on the surface (as high as its largest side, as wide as
    /// its box's diagonal), every room point above the surface either
    /// beside it or over it.
    private func freeScale(at hit: (point: SIMD3<Float>, normal: SIMD3<Float>)) -> Float {
        let big = max(extent.x, extent.y, extent.z)
        // the cylinder's radius per metre of the largest side
        let radius = 0.6 * simd_length(extent) / big
        // the largest side in metres that fits
        var side = Float.greatestFiniteMagnitude
        forEachRoomVertex { v in
            let rel = v - hit.point
            let y = simd_dot(rel, hit.normal)
            // (not the surface itself and its noise, nor what is far away)
            guard y > 0.05, simd_length_squared(rel) < 36 else { return }
            let d = simd_length(rel - y * hit.normal)
            side = min(side, max(d / radius, y))
        }
        return side == .greatestFiniteMagnitude ? side : side * 0.95 / big
    }

    // MARK: the scanned room

    private func meshAnchors() -> [ARMeshAnchor] {
        view?.session.currentFrame?.anchors.compactMap { $0 as? ARMeshAnchor } ?? []
    }

    private func forEachRoomVertex(_ body: (SIMD3<Float>) -> Void) {
        for a in meshAnchors() {
            let g = a.geometry.vertices
            let base = g.buffer.contents().advanced(by: g.offset)
            for i in 0..<g.count {
                let f = base.advanced(by: i * g.stride).assumingMemoryBound(to: Float.self)
                let w = a.transform * SIMD4(f[0], f[1], f[2], 1)
                body(SIMD3(w.x, w.y, w.z))
            }
        }
    }

    /// The room's triangles near the model, in the model's coordinates.
    private func room() -> ArrrRoom? {
        guard let model else { return nil }
        let toModel = model.transformMatrix(relativeTo: nil).inverse
        let scale = max(holder.scale.x, 1e-6)
        let m = margin / scale
        // (the model's box with a border: what lies further away cannot
        // touch it)
        let lo = center - extent * 0.6 - SIMD3(repeating: m * 2)
        let hi = center + extent * 0.6 + SIMD3(repeating: m * 2)
        var out: [Float] = []
        for a in meshAnchors() {
            let t = toModel * a.transform
            let g = a.geometry.vertices
            let base = g.buffer.contents().advanced(by: g.offset)
            var local = [SIMD3<Float>](repeating: SIMD3(repeating: 0), count: g.count)
            for i in 0..<g.count {
                let f = base.advanced(by: i * g.stride).assumingMemoryBound(to: Float.self)
                let w = t * SIMD4(f[0], f[1], f[2], 1)
                local[i] = SIMD3(w.x, w.y, w.z)
            }
            let faces = a.geometry.faces
            guard faces.indexCountPerPrimitive == 3 else { continue }
            let fb = faces.buffer.contents()
            let index: (Int) -> Int = faces.bytesPerIndex == 2
                ? { Int(fb.advanced(by: $0 * 2).assumingMemoryBound(to: UInt16.self).pointee) }
                : { Int(fb.advanced(by: $0 * 4).assumingMemoryBound(to: UInt32.self).pointee) }
            for k in 0..<faces.count {
                let (i0, i1, i2) = (index(k * 3), index(k * 3 + 1), index(k * 3 + 2))
                guard i0 < local.count, i1 < local.count, i2 < local.count else { continue }
                let (p, q, r) = (local[i0], local[i1], local[i2])
                let tlo = simd_min(p, simd_min(q, r))
                let thi = simd_max(p, simd_max(q, r))
                if tlo.x > hi.x || tlo.y > hi.y || tlo.z > hi.z || thi.x < lo.x || thi.y < lo.y || thi.z < lo.z {
                    continue
                }
                out.append(contentsOf: [p.x, p.y, p.z, q.x, q.y, q.z, r.x, r.y, r.z])
            }
        }
        return ArrrRoom(triangles: out, margin: m)
    }

    /// The model shaped around the room by the app, in the same place.
    func shapeAroundRoom() {
        guard let reshape, let old = model, isPlaced, !isBusy, let room = room() else { return }
        isBusy = true
        status = labels.shaping
        Task {
            do {
                let mesh = try await reshape(room)
                let new = try Self.entity(of: .mesh(mesh))
                // (the same coordinates: the same place in the holder)
                new.transform = old.transform
                holder.removeChild(old)
                holder.addChild(new)
                model = new
                // (shaped for this size and place: no fitting on top)
                userScale = holder.scale.x / unit
                if fits { fits = false }
                status = ""
            } catch {
                status = Self.text(of: error)
            }
            isBusy = false
        }
    }

    /// The camera's picture of the room, upright as the device is held.
    func takeRoomPicture() {
        guard let onRoomPicture, let view, let frame = view.session.currentFrame else { return }
        var image = CIImage(cvPixelBuffer: frame.capturedImage)
        switch view.window?.windowScene?.interfaceOrientation ?? .portrait {
        case .portrait: image = image.oriented(.right)
        case .portraitUpsideDown: image = image.oriented(.left)
        case .landscapeLeft: image = image.oriented(.down)
        default: break
        }
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let jpeg = CIContext().jpegRepresentation(of: image, colorSpace: space, options: [:]) else { return }
        onRoomPicture(jpeg)
        status = labels.pictureTaken
    }
}

private struct RoomContainer: UIViewRepresentable {
    let controller: RoomController

    func makeUIView(context: Context) -> ARView {
        controller.makeView()
    }

    func updateUIView(_ view: ARView, context: Context) {}

    static func dismantleUIView(_ view: ARView, coordinator: ()) {
        view.session.pause()
    }
}

@MainActor
struct RoomScreen: View {
    @StateObject private var controller: RoomController
    private let labels: ArrrLabels
    private let onClose: () -> Void

    init(source: ArrrSource, size: Float, reshape: (@Sendable (ArrrRoom) async throws -> ArrrMesh)?,
         onRoomPicture: ((Data) -> Void)?, labels: ArrrLabels, onClose: @escaping () -> Void) {
        _controller = StateObject(wrappedValue: RoomController(source: source, size: size, reshape: reshape,
                                                               onRoomPicture: onRoomPicture, labels: labels))
        self.labels = labels
        self.onClose = onClose
    }

    var body: some View {
        ZStack {
            RoomContainer(controller: controller).ignoresSafeArea()
            VStack(spacing: 10) {
                HStack {
                    Button(labels.close, systemImage: "xmark") {
                        controller.pause()
                        onClose()
                    }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .background(.regularMaterial, in: Circle())
                    Spacer()
                }
                Spacer()
                if !controller.status.isEmpty {
                    Text(controller.status)
                        .font(.callout)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                }
                if controller.isBusy {
                    ProgressView().padding(8).background(.regularMaterial, in: Circle())
                }
                if controller.isPlaced, !controller.isBusy {
                    VStack(spacing: 8) {
                        if controller.hasLidar {
                            Toggle(labels.fit, isOn: $controller.fits)
                        }
                        if controller.canReshape {
                            Button(labels.shape, systemImage: "square.on.square.dashed") { controller.shapeAroundRoom() }
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        if controller.canTakePicture {
                            Button(labels.roomPicture, systemImage: "photo") { controller.takeRoomPicture() }
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                    }
                    .padding(12)
                    .frame(maxWidth: 420)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                }
            }
            .padding()
        }
        .preferredColorScheme(.dark)
    }
}
#endif
