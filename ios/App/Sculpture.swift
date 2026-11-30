import QuickLook
import SceneKit
import SwiftUI

/// The BulbTracer: the object as a triangle mesh, seen in AR (USDZ in
/// Quick Look) or shared as OBJ, PLY or STL for 3D printing and other
/// programs.
@MainActor
@Observable
final class Sculptor {
    var resolution = 192
    var colours = true
    var smoothing = 2
    /// the model's size in AR, in metres
    var size = 0.3

    var progress: Double?
    var status = ""
    var error: String?
    var usdz: URL?
    var files: [URL] = []
    /// the traced mesh and its scene (the room view shapes the object
    /// around the room from them)
    @ObservationIgnored private(set) var mesh: Mesh?
    @ObservationIgnored private(set) var traced: FractalScene?
    /// the traced scene's text: the model is of the scene on screen only
    /// while the two are the same
    private(set) var tracedText: String?
    @ObservationIgnored private var job: RenderJob?

    var busy: Bool { job != nil }

    func trace(_ scene: FractalScene, name: String) {
        guard !busy, let s = try? scene.copy() else { return }
        let job = RenderJob { stage, part in
            Task { @MainActor [weak self] in
                guard let self, self.job != nil else { return }
                self.progress = part
                self.status = stage
            }
        }
        self.job = job
        usdz = nil
        files = []
        mesh = nil
        traced = nil
        tracedText = nil
        progress = 0
        status = String(localized: "Tracing")
        let (res, col, smooth, size) = (resolution, colours, smoothing, size)
        Task.detached(priority: .userInitiated) {
            do {
                let mesh = try Mesh(tracing: s, resolution: res, colours: col, smoothing: smooth, size: size, job: job)
                guard mesh.faceCount > 0 else { throw EngineError(String(localized: "No surface found: the object may be bigger than the view.")) }
                let dir = FileManager.default.temporaryDirectory.appendingPathComponent("mesh-\(UUID().uuidString)")
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                var out: [URL] = []
                for ext in ["obj", "ply", "stl"] {
                    let u = dir.appendingPathComponent(name).appendingPathExtension(ext)
                    try mesh.save(to: u)
                    out.append(u)
                }
                let u = dir.appendingPathComponent(name).appendingPathExtension("usdz")
                try mesh.scene().write(to: u, options: nil, delegate: nil, progressHandler: nil)
                let faces = mesh.faceCount
                let ready = out
                await MainActor.run { [weak self] in
                    guard let self, self.job === job else { return }
                    self.job = nil
                    self.progress = nil
                    self.status = String(localized: "\(faces.formatted()) triangles")
                    self.files = ready
                    self.mesh = mesh
                    self.traced = s
                    self.tracedText = s.text
                    self.usdz = FileManager.default.fileExists(atPath: u.path) ? u : nil
                }
            } catch {
                await MainActor.run { [weak self] in
                    guard let self, self.job === job else { return }
                    self.job = nil
                    self.progress = nil
                    self.status = ""
                    if !job.isStopped { self.error = "\(error)" }
                }
            }
        }
    }

    func stop() {
        job?.stop()
        job = nil
        progress = nil
        status = ""
    }
}

/// A traced mesh of the engine.
final class Mesh: @unchecked Sendable {
    let ptr: OpaquePointer

    private static let report: mb3d_progress = { user, stage, done, total in
        guard let user else { return 0 }
        let job = Unmanaged<RenderJob>.fromOpaque(user).takeUnretainedValue()
        let name = stage.map { String(cString: $0) } ?? ""
        job.progress(name, total > 0 ? Double(done) / Double(total) : 0)
        return job.isStopped ? 1 : 0
    }

    init(tracing scene: FractalScene, resolution: Int, colours: Bool, smoothing: Int, size: Double, job: RenderJob) throws {
        let me = Unmanaged.passUnretained(job).toOpaque()
        guard let p = mb3d_mesh_trace(scene.ptr, UInt32(resolution), colours ? 1 : 0, UInt32(smoothing), size, Mesh.report, me)
        else { throw EngineError(Engine.lastError()) }
        ptr = p
    }

    /// The object traced again where `like` lies, keeping `margin` away
    /// from a scanned room's `triangles` (9 numbers each), both in `like`'s
    /// coordinates: the new mesh lies over `like`.
    init(tracing scene: FractalScene, resolution: Int, colours: Bool, smoothing: Int, like: Mesh, triangles: [Float],
         margin: Double, job: RenderJob) throws {
        let me = Unmanaged.passUnretained(job).toOpaque()
        let p = triangles.withUnsafeBufferPointer { t in
            mb3d_mesh_trace_around(scene.ptr, UInt32(resolution), colours ? 1 : 0, UInt32(smoothing), like.ptr,
                                   t.baseAddress, t.count / 9, margin, Mesh.report, me)
        }
        guard let p else { throw EngineError(Engine.lastError()) }
        ptr = p
    }

    deinit {
        mb3d_mesh_free(ptr)
    }

    var vertexCount: Int { Int(mb3d_mesh_vertex_count(ptr)) }
    var faceCount: Int { Int(mb3d_mesh_face_count(ptr)) }

    /// OBJ, PLY or STL by the file's extension.
    func save(to url: URL) throws {
        if url.path.withCString({ mb3d_mesh_save(ptr, $0) }) != 0 { throw EngineError(Engine.lastError()) }
    }

    /// A SceneKit scene of the mesh (vertex colours when traced with them).
    func scene() -> SCNScene {
        let n = vertexCount
        let f = faceCount
        let v = Data(bytes: mb3d_mesh_vertices(ptr), count: n * 3 * 4)
        let nm = Data(bytes: mb3d_mesh_normals(ptr), count: n * 3 * 4)
        let idx = Data(bytes: mb3d_mesh_faces(ptr), count: f * 3 * 4)
        var sources = [
            SCNGeometrySource(data: v, semantic: .vertex, vectorCount: n, usesFloatComponents: true,
                              componentsPerVector: 3, bytesPerComponent: 4, dataOffset: 0, dataStride: 12),
            SCNGeometrySource(data: nm, semantic: .normal, vectorCount: n, usesFloatComponents: true,
                              componentsPerVector: 3, bytesPerComponent: 4, dataOffset: 0, dataStride: 12),
        ]
        if let c = mb3d_mesh_colors(ptr) {
            // red, green, blue, palette position: the first three
            sources.append(SCNGeometrySource(data: Data(bytes: c, count: n * 4 * 4), semantic: .color, vectorCount: n,
                                             usesFloatComponents: true, componentsPerVector: 3, bytesPerComponent: 4,
                                             dataOffset: 0, dataStride: 16))
        }
        let element = SCNGeometryElement(data: idx, primitiveType: .triangles, primitiveCount: f, bytesPerIndex: 4)
        let geometry = SCNGeometry(sources: sources, elements: [element])
        let m = SCNMaterial()
        m.lightingModel = .physicallyBased
        m.diffuse.contents = mb3d_mesh_colors(ptr) == nil ? UIColor(white: 0.8, alpha: 1) : UIColor.white
        m.roughness.contents = 0.5
        m.isDoubleSided = true
        geometry.materials = [m]
        let scene = SCNScene()
        scene.rootNode.addChildNode(SCNNode(geometry: geometry))
        return scene
    }
}

extension Mesh {
    /// The mesh for the room view: the palette's colours as a strip
    /// picture the vertices point into by their palette position.
    func arrr() -> ArrrMesh {
        let n = vertexCount
        let f = faceCount
        func vectors(_ p: UnsafePointer<Float>?) -> [SIMD3<Float>] {
            guard let p else { return [] }
            return (0..<n).map { SIMD3(p[$0 * 3], p[$0 * 3 + 1], p[$0 * 3 + 2]) }
        }
        var out = ArrrMesh(positions: vectors(mb3d_mesh_vertices(ptr)), normals: vectors(mb3d_mesh_normals(ptr)),
                           indices: Array(UnsafeBufferPointer(start: mb3d_mesh_faces(ptr), count: f * 3)))
        guard let c = mb3d_mesh_colors(ptr), n > 0 else { return out }
        var lo = Float.greatestFiniteMagnitude
        var hi = -Float.greatestFiniteMagnitude
        for i in 0..<n where c[i * 4 + 3].isFinite {
            lo = min(lo, c[i * 4 + 3])
            hi = max(hi, c[i * 4 + 3])
        }
        guard lo <= hi else { return out }
        let span = max(hi - lo, 1e-9)
        let bins = 256
        var sums = [SIMD3<Float>](repeating: SIMD3(repeating: 0), count: bins)
        var counts = [Float](repeating: 0, count: bins)
        var uvs = [SIMD2<Float>](repeating: SIMD2(0.5, 0.5), count: n)
        for i in 0..<n {
            let t = c[i * 4 + 3].isFinite ? (c[i * 4 + 3] - lo) / span : 0
            let b = min(bins - 1, max(0, Int(t * Float(bins))))
            sums[b] += SIMD3(c[i * 4], c[i * 4 + 1], c[i * 4 + 2])
            counts[b] += 1
            uvs[i] = SIMD2((Float(b) + 0.5) / Float(bins), 0.5)
        }
        // (a bin without vertices takes its nearest neighbour's colour)
        let filled = (0..<bins).filter { counts[$0] > 0 }
        var pixels = [UInt8](repeating: 255, count: bins * 4)
        for b in 0..<bins {
            guard let from = filled.min(by: { abs($0 - b) < abs($1 - b) }) else { break }
            let colour = sums[from] / counts[from]
            for k in 0..<3 {
                pixels[b * 4 + k] = UInt8(min(255, max(0, (colour[k] * 255).rounded())))
            }
        }
        let image = pixels.withUnsafeMutableBytes { raw -> CGImage? in
            CGContext(data: raw.baseAddress, width: bins, height: 1, bitsPerComponent: 8, bytesPerRow: bins * 4,
                      space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)?.makeImage()
        }
        if let image {
            out.uvs = uvs
            out.baseColor = image
        }
        return out
    }
}

extension Sculptor {
    /// The room view of the traced object: placed and fitted in the
    /// scanned room, shaped around it by the engine on request.
    @MainActor
    func roomView(studio: Studio, close: @escaping () -> Void) -> some View {
        var labels = ArrrLabels()
        labels.close = String(localized: "Close")
        labels.scan = String(localized: "Move the device slowly to scan the room, then tap where the object should stand.")
        labels.noSurface = String(localized: "No surface found there.")
        labels.fit = String(localized: "Fit to the free space")
        labels.shape = String(localized: "Shape around the room")
        labels.shaping = String(localized: "Shaping around the room…")
        labels.roomPicture = String(localized: "Room as background picture")
        labels.pictureTaken = String(localized: "The room's picture is now the scene's background.")
        labels.needsDevice = String(localized: "AR needs a real device.")
        labels.madeSmaller = { cm in String(localized: "Made smaller to fit: \(cm) cm") }
        let (like, scene) = (mesh, traced)
        let (res, col, smooth) = (resolution, colours, smoothing)
        return ArrrView(
            source: .mesh(mesh?.arrr() ?? ArrrMesh(positions: [], normals: [], indices: [])),
            size: Float(size),
            reshape: { room in
                guard let like, let scene else { throw EngineError(String(localized: "Trace the object first.")) }
                let m = try Mesh(tracing: scene, resolution: res, colours: col, smoothing: smooth, like: like,
                                 triangles: room.triangles, margin: Double(room.margin), job: RenderJob { _, _ in })
                guard m.faceCount > 0 else { throw EngineError(String(localized: "Nothing of the object is left there.")) }
                return m.arrr()
            },
            onRoomPicture: { studio.setBackground(imageData: $0) },
            labels: labels,
            onClose: close
        )
    }
}

struct SculptureView: View {
    let studio: Studio
    @Bindable var sculptor: Sculptor
    /// (in the panel beside the picture)
    let close: () -> Void
    @State private var preview: URL?
    @State private var inRoom = false
    /// what to open once the running trace is done
    @State private var wanted: Showing?

    private enum Showing { case room, quickLook }

    /// The traced model is of the scene as it is now.
    private var isCurrent: Bool {
        guard let t = sculptor.tracedText else { return false }
        return studio.currentScene?.text == t
    }

    private func trace() {
        if let s = studio.currentScene { sculptor.trace(s, name: studio.title) }
    }

    /// Opens the model in the room or in Quick Look, tracing it first when
    /// it is missing or of an earlier scene.
    private func show(_ what: Showing) {
        guard isCurrent else {
            wanted = what
            trace()
            return
        }
        switch what {
        case .room: inRoom = sculptor.mesh != nil
        case .quickLook: preview = sculptor.usdz
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker("Detail", selection: $sculptor.resolution) {
                        Text("Low (128)").tag(128)
                        Text("Medium (192)").tag(192)
                        Text("High (320)").tag(320)
                        Text("Very high (512)").tag(512)
                    }
                    Toggle("Colours from the palette", isOn: $sculptor.colours)
                    Stepper("Smoothing: \(sculptor.smoothing)", value: $sculptor.smoothing, in: 0...20)
                    Picker("Size in AR", selection: $sculptor.size) {
                        Text("10 cm").tag(0.1)
                        Text("30 cm").tag(0.3)
                        Text("1 m").tag(1.0)
                        Text("3 m").tag(3.0)
                    }
                } footer: {
                    Text("The object in a cube around the scene's centre, as the desktop's BulbTracer traces it. More detail takes longer and makes bigger files.")
                }
                Section {
                    if sculptor.busy {
                        ProgressView(value: sculptor.progress ?? 0)
                        Text(sculptor.status).font(.caption).foregroundStyle(.secondary)
                        Button("Stop", systemImage: "stop.fill", role: .destructive) {
                            wanted = nil
                            sculptor.stop()
                        }
                    } else {
                        // (one tap: the object is traced first when there is
                        // no model of the scene as it is now)
                        Button("See it in your room", systemImage: "sofa") { show(.room) }
                        Button("See it in AR", systemImage: "arkit") { show(.quickLook) }
                        Button("Trace the object", systemImage: "cube.transparent") { trace() }
                        if !sculptor.status.isEmpty, isCurrent {
                            Text(sculptor.status).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                .disabled(studio.currentScene == nil)
                // (the files of the scene as it is now only: after a change
                // they would be the object from before)
                if !sculptor.busy, isCurrent, sculptor.usdz != nil || !sculptor.files.isEmpty {
                    Section("The model") {
                        if let u = sculptor.usdz {
                            ShareLink(item: u) { Label("Share as USDZ", systemImage: "square.and.arrow.up") }
                        }
                        ForEach(sculptor.files, id: \.self) { f in
                            ShareLink(item: f) {
                                Label("Share as \(f.pathExtension.uppercased())", systemImage: "square.and.arrow.up")
                            }
                        }
                    }
                }
            }
            .navigationTitle("3D model")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark", action: close)
                }
            }
            .quickLookPreview($preview)
            .onChange(of: sculptor.busy) {
                // (the trace asked for by a tap on "See it ...": open it)
                if !sculptor.busy, let w = wanted {
                    wanted = nil
                    if isCurrent { show(w) }
                }
            }
            .fullScreenCover(isPresented: $inRoom) {
                sculptor.roomView(studio: studio) { inRoom = false }
            }
            .alert("3D model", isPresented: Binding(
                get: { sculptor.error != nil },
                set: { if !$0 { sculptor.error = nil } }
            )) {
                Button("OK") {}
            } message: {
                Text(sculptor.error ?? "")
            }
        }
    }
}
