import SwiftUI

@main
struct MB3DApp: App {
    @State private var studio: Studio
    /// flying with the keyboard's keys (Keyboard.swift)
    @State private var keys: KeyFlight

    init() {
        // (the engine first: the studio lists its examples)
        Engine.start()
        let s = Studio()
        _studio = State(initialValue: s)
        _keys = State(initialValue: KeyFlight(studio: s))
    }

    var body: some Scene {
        WindowGroup {
            ContentView(studio: studio)
        }
        // the menu bar (iPadOS 26) and the keyboard's shortcuts
        .commands {
            CommandGroup(after: .newItem) {
                Button("Scenes") { studio.showScenes = true }
                    .keyboardShortcut("o", modifiers: .command)
                Button("Save") { studio.save() }
                    .keyboardShortcut("s", modifiers: .command)
                    .disabled(studio.selected == nil)
            }
            // (in the menu, not on the toolbar's buttons: they work with
            // the toolbar hidden too)
            CommandGroup(replacing: .undoRedo) {
                Button("Undo") { studio.undo() }
                    .keyboardShortcut("z", modifiers: .command)
                    .disabled(!studio.canUndo)
                Button("Redo") { studio.redo() }
                    .keyboardShortcut("z", modifiers: [.command, .shift])
                    .disabled(!studio.canRedo)
            }
            CommandGroup(after: .pasteboard) {
                Divider()
                Button("Copy parameters") { studio.copyParameters() }
                    .keyboardShortcut("c", modifiers: [.command, .shift])
                    .disabled(studio.selected == nil)
                Button("Paste parameters") { studio.pasteParameters() }
                    .keyboardShortcut("v", modifiers: [.command, .shift])
            }
            CommandMenu("Picture") {
                Button("Render") { studio.render() }
                    .keyboardShortcut("r", modifiers: .command)
                Button("Monte Carlo (soft light)") { studio.renderMonteCarlo() }
                    .keyboardShortcut("r", modifiers: [.command, .shift])
                Button("Stop") { studio.stop() }
                    .keyboardShortcut(".", modifiers: .command)
                Button("Save to Photos") { studio.saveToPhotos() }
                    .keyboardShortcut("s", modifiers: [.command, .shift])
                    .disabled(studio.image == nil)
                Divider()
                Button("Picture only") { studio.pictureOnly.toggle() }
                    .keyboardShortcut("f", modifiers: [.command, .shift])
                Button("Look closer") { studio.inspecting.toggle() }
                    .keyboardShortcut("l", modifiers: .command)
                Divider()
                Button("Variations") { studio.breeding = true }
                    .keyboardShortcut("b", modifiers: .command)
                Button("Animation") { studio.panel = .animation }
                Button("3D model and AR") { studio.panel = .model }
            }
            CommandMenu("Camera") {
                Button("Back to the opened view") { studio.resetView() }
                    .keyboardShortcut("0", modifiers: [.command, .shift])
                    .disabled(studio.selected == nil)
                Divider()
                // (the keys held down: Keyboard.swift; shown, not chosen)
                Text("Arrow keys: look around")
                Text("W, S: fly forward and back")
                Text("A, D: slide left and right")
                Text("R, F: slide up and down")
                Text("Q, E: roll")
                Text("Shift: faster, Option: finer")
            }
            CommandMenu("Settings") {
                ForEach(Array(SettingsPage.allCases.enumerated()), id: \.element) { i, p in
                    Button {
                        studio.panel = studio.panel == .settings(p) ? nil : .settings(p)
                    } label: {
                        Text(p.title)
                    }
                    .keyboardShortcut(KeyEquivalent(Character(String((i + 1) % 10))), modifiers: .command)
                }
            }
        }
    }
}
