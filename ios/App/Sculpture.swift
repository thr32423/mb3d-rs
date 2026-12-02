import SwiftUI
import UIKit

/// The BulbTracer: the object as a triangle mesh, seen in the room (AR) or
/// shared as USDZ, OBJ, PLY or STL for 3D printing and other programs.
@MainActor
@Observable
final class Sculptor {
    /// (512: about as fine as the picture of the object)
    var resolution = 512
    var colours = true
    var smoothing = 2
    /// the model's size in AR, in metres
    var size = 0.3

    var progress: Double?
    var status = ""
    var error: String?
    /// the traced mesh and its scene (the room view shapes the object
    /// around the room from them)
    @ObservationIgnored private(set) var mesh: Mesh?
    @ObservationIgnored private(set) var traced: FractalScene?
    /// the traced scene's text: the model is of the scene on screen only
    /// while the two are the same
    private(set) var tracedText: String?
    /// the files' name
    @ObservationIgnored private var name = "model"
    /// the model's files written so far, by extension (written when asked
    /// for: at high detail each is hundreds of megabytes)
    @ObservationIgnored private var written: [String: URL] = [:]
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
        mesh = nil
        traced = nil
        tracedText = nil
        written = [:]
        self.name = name
        progress = 0
        status = String(localized: "Tracing")
        let (res, col, smooth, size) = (resolution, colours, smoothing, size)
        Task.detached(priority: .userInitiated) {
            do {
                let mesh = try Mesh(tracing: s, resolution: res, colours: col, smoothing: smooth, size: size, job: job)
                guard mesh.faceCount > 0 else { throw EngineError(String(localized: "No surface found: the object may be bigger than the view.")) }
                let faces = mesh.faceCount
                await MainActor.run { [weak self] in
                    guard let self, self.job === job else { return }
                    self.job = nil
                    self.progress = nil
                    self.status = String(localized: "\(faces.formatted()) triangles")
                    self.mesh = mesh
                    self.traced = s
                    self.tracedText = s.text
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

    /// The model as a file of the type `ext` (usdz, obj, ply, stl),
    /// written the first time it is asked for.
    func file(_ ext: String) async throws -> URL {
        if let u = written[ext], FileManager.default.fileExists(atPath: u.path) { return u }
        guard let mesh else { throw EngineError(String(localized: "Trace the object first.")) }
        let name = self.name
        let u = try await Task.detached(priority: .userInitiated) { () throws -> URL in
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("mesh-\(UUID().uuidString)")
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let u = dir.appendingPathComponent(name).appendingPathExtension(ext)
            try mesh.save(to: u)
            return u
        }.value
        written[ext] = u
        return u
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

    /// OBJ, PLY, STL or USDZ by the file's extension (USDZ with the
    /// palette's colours as a picture: Quick Look shows no vertex colours).
    func save(to url: URL) throws {
        if url.path.withCString({ mb3d_mesh_save(ptr, $0) }) != 0 { throw EngineError(Engine.lastError()) }
    }
}

extension Mesh {
    /// The mesh for the room view, with the engine's picture of its
    /// colours (RealityKit shows no vertex colours).
    func arrr() -> ArrrMesh {
        let n = vertexCount
        let f = faceCount
        func vectors(_ p: UnsafePointer<Float>?) -> [SIMD3<Float>] {
            guard let p else { return [] }
            return (0..<n).map { SIMD3(p[$0 * 3], p[$0 * 3 + 1], p[$0 * 3 + 2]) }
        }
        var out = ArrrMesh(positions: vectors(mb3d_mesh_vertices(ptr)), normals: vectors(mb3d_mesh_normals(ptr)),
                           indices: Array(UnsafeBufferPointer(start: mb3d_mesh_faces(ptr), count: f * 3)))
        // the engine's picture of the colours: the palette along it, darker
        // towards the top for the crevices
        var w = 0
        var h = 0
        guard n > 0, let map = mb3d_mesh_colour_map(ptr, &w, &h), let places = mb3d_mesh_colour_places(ptr), w > 0, h > 0,
              let provider = CGDataProvider(data: Data(bytes: map, count: w * h * 4) as CFData),
              let image = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4,
                                  space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                                  provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return out }
        // (RealityKit counts the picture's places from the bottom)
        out.uvs = (0..<n).map { SIMD2(places[$0 * 2], 1 - places[$0 * 2 + 1]) }
        out.baseColor = image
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
        labels.scan = String(localized: "Move the device slowly so it can see the surfaces around you, then tap where the object should stand.")
        labels.noSurface = String(localized: "No surface found there.")
        labels.fit = String(localized: "Fit to the free space")
        labels.shape = String(localized: "Shape around what is there")
        labels.shaping = String(localized: "Shaping around what is there…")
        labels.roomPicture = String(localized: "Camera picture as background")
        labels.pictureTaken = String(localized: "The camera's picture is now the scene's background.")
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
    @State private var inRoom = false
    /// open the room once the running trace is done
    @State private var wanted = false
    /// the file being written for sharing, and the one to share
    @State private var writing: String?
    @State private var sharing: SharedFile?

    private struct SharedFile: Identifiable {
        let url: URL
        var id: URL { url }
    }

    /// The traced model is of the scene as it is now.
    private var isCurrent: Bool {
        guard let t = sculptor.tracedText else { return false }
        return studio.currentScene?.text == t
    }

    private func trace() {
        if let s = studio.currentScene { sculptor.trace(s, name: studio.title) }
    }

    /// Opens the model in the room, tracing it first when it is missing or
    /// of an earlier scene.
    private func show() {
        guard isCurrent else {
            wanted = true
            trace()
            return
        }
        inRoom = sculptor.mesh != nil
    }

    private func share(_ ext: String) {
        writing = ext
        Task {
            do {
                sharing = SharedFile(url: try await sculptor.file(ext))
            } catch {
                sculptor.error = "\(error)"
            }
            writing = nil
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
                            wanted = false
                            sculptor.stop()
                        }
                    } else {
                        // (one tap: the object is traced first when there is
                        // no model of the scene as it is now)
                        Button("See it in AR", systemImage: "arkit") { show() }
                        Button("Trace the object", systemImage: "cube.transparent") { trace() }
                        if !sculptor.status.isEmpty, isCurrent {
                            Text(sculptor.status).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                .disabled(studio.currentScene == nil)
                // (the files of the scene as it is now only: after a change
                // they would be the object from before)
                if !sculptor.busy, isCurrent {
                    Section("The model") {
                        ForEach(["usdz", "obj", "ply", "stl"], id: \.self) { ext in
                            Button {
                                share(ext)
                            } label: {
                                HStack {
                                    Label("Share as \(ext.uppercased())", systemImage: "square.and.arrow.up")
                                    if writing == ext {
                                        Spacer()
                                        ProgressView()
                                    }
                                }
                            }
                            .disabled(writing != nil)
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
            .onChange(of: sculptor.busy) {
                // (the trace asked for by a tap on "See it ...": open it)
                if !sculptor.busy, wanted {
                    wanted = false
                    if isCurrent { show() }
                }
            }
            .fullScreenCover(isPresented: $inRoom) {
                sculptor.roomView(studio: studio) { inRoom = false }
            }
            .sheet(item: $sharing) { f in
                ShareSheet(url: f.url)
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

/// The system's share sheet for a file.
private struct ShareSheet: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [url], applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
