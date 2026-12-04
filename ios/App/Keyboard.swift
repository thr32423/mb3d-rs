import GameController
import UIKit

/// Flying with a hardware keyboard (Magic Keyboard, any Bluetooth one), as
/// in a game: the keys act while they are held down, the picture follows
/// as with the fingers, and the full picture comes when the last key is
/// let go.
///
/// - arrow keys: look around
/// - W / S: fly forward and back
/// - A / D: slide left and right, R / F: up and down
/// - Q / E: roll
/// - Shift: four times as fast, Option: four times as fine
///
/// Nothing happens while text is typed or with ⌘ or Control held (the
/// menu's shortcuts). The keys come from GameController's keyboard: it
/// sees them whatever view has the focus.
@MainActor
final class KeyFlight: NSObject {
    private let studio: Studio
    private var link: CADisplayLink?
    private var last: CFTimeInterval = 0
    private var flying = false
    private var observer: NSObjectProtocol?

    init(studio: Studio) {
        self.studio = studio
        super.init()
        hook(GCKeyboard.coalesced)
        observer = NotificationCenter.default.addObserver(
            forName: .GCKeyboardDidConnect, object: nil, queue: .main
        ) { [weak self] note in
            let kb = note.object as? GCKeyboard
            Task { @MainActor in self?.hook(kb) }
        }
    }

    private func hook(_ kb: GCKeyboard?) {
        kb?.keyboardInput?.keyChangedHandler = { [weak self] _, _, _, _ in
            Task { @MainActor in self?.changed() }
        }
    }

    /// A key went down or up: the flight starts if a key of it is held.
    private func changed() {
        guard link == nil, steering() != nil else { return }
        last = CACurrentMediaTime()
        let l = CADisplayLink(target: self, selector: #selector(tick(_:)))
        l.add(to: .main, forMode: .common)
        link = l
    }

    @objc private func tick(_ l: CADisplayLink) {
        let now = l.timestamp
        // (at most a tenth of a second: after a pause the camera does not jump)
        let dt = min(0.1, max(0, now - last))
        last = now
        guard let s = steering() else {
            link?.invalidate()
            link = nil
            if flying {
                flying = false
                studio.gestureEnded()
            }
            return
        }
        flying = true
        let k = dt * s.speed
        // (the same calls as the fingers: a drag, a pinch, a twist)
        if s.look != .zero {
            studio.look(dx: -s.look.x * 0.5 * k, dy: s.look.y * 0.5 * k, height: 1)
        }
        if s.slide != .zero {
            studio.slide(dx: -s.slide.x * 0.4 * k, dy: s.slide.y * 0.4 * k, height: 1)
        }
        if s.fly != 0 {
            studio.pinch(scale: exp(s.fly * 0.35 * k))
        }
        if s.roll != 0 {
            studio.twist(radians: s.roll * 1.0 * k)
        }
    }

    private struct Steering {
        var look = CGPoint.zero
        var slide = CGPoint.zero
        var fly = 0.0
        var roll = 0.0
        var speed = 1.0
    }

    /// The keys held now, or nil when none of them steers (or when they
    /// are for something else).
    private func steering() -> Steering? {
        guard let input = GCKeyboard.coalesced?.keyboardInput else { return nil }
        func down(_ codes: GCKeyCode...) -> Bool {
            codes.contains { input.button(forKeyCode: $0)?.isPressed == true }
        }
        func axis(_ minus: Bool, _ plus: Bool) -> Double {
            (plus ? 1 : 0) - (minus ? 1 : 0)
        }
        if down(.leftGUI, .rightGUI, .leftControl, .rightControl) { return nil }
        var s = Steering()
        s.look = CGPoint(x: axis(down(.leftArrow), down(.rightArrow)),
                         y: axis(down(.downArrow), down(.upArrow)))
        s.fly = axis(down(.keyS), down(.keyW))
        s.slide = CGPoint(x: axis(down(.keyA), down(.keyD)), y: axis(down(.keyF), down(.keyR)))
        s.roll = axis(down(.keyQ), down(.keyE))
        guard s.look != .zero || s.slide != .zero || s.fly != 0 || s.roll != 0 else { return nil }
        if studio.showScenes || studio.breeding || FirstResponder.isTyping { return nil }
        if down(.leftShift, .rightShift) { s.speed *= 4 }
        if down(.leftAlt, .rightAlt) { s.speed /= 4 }
        return s
    }
}

/// Whether a text field or text view has the keyboard now.
enum FirstResponder {
    fileprivate static weak var found: UIResponder?

    @MainActor static var isTyping: Bool {
        found = nil
        UIApplication.shared.sendAction(#selector(UIResponder.mb3dFindFirstResponder), to: nil, from: nil, for: nil)
        return found is UITextInput
    }
}

extension UIResponder {
    @objc fileprivate func mb3dFindFirstResponder() {
        FirstResponder.found = self
    }
}
