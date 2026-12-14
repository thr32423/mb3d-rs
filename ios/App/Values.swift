import CoreGraphics
import SwiftUI

// A formula's values by touch: each row explains its value, shows where
// it usually lies (from the example files) and its default, and changes
// it by slider, − / + (held: repeated) or a number pad; the same value can
// be changed on the picture itself (a wide bar along its bottom), chosen
// from five small pictures, or pinned onto the picture.

/// The range most example files' values of a formula setting lie in.
struct UsualRange: Sendable {
    var lo: Double
    var hi: Double
    var count: Int
}

/// A value of a `[formula]` section of the scene.
struct ValueTarget: Hashable {
    var section: Int
    var key: String
    var formula: String
}

/// The usual values of every formula setting, read once from the example
/// files (in the background: it opens every example).
@MainActor
@Observable
final class ValueRanges {
    static let shared = ValueRanges()
    private(set) var table: [String: UsualRange] = [:]
    @ObservationIgnored private var loading = false

    func load() {
        guard !loading else { return }
        loading = true
        Task {
            table = await Task.detached(priority: .utility) { Engine.formulaValueRanges() }.value
        }
    }

    func usual(_ formula: String, _ key: String) -> UsualRange? {
        table[formula.lowercased() + "\t" + key.lowercased()]
    }
}

/// What a formula's values do, from the Formula book (labels `@MB:...`).
@MainActor
enum FormulaHelp {
    private static var cache: [String: [String: String]] = [:]

    static func about(_ formula: String, _ key: String) -> String? {
        if cache[formula] == nil {
            var d: [String: String] = [:]
            for v in Engine.formulaPage(formula, examples: 0)?.values ?? [] where !v.about.isEmpty {
                d[v.name.lowercased()] = v.about
            }
            cache[formula] = d
        }
        return cache[formula]?[key.lowercased()]
    }

    private static var wholes: [String: Set<String>] = [:]

    /// The setting takes whole numbers only (a power, a switch 0/1).
    static func isWhole(_ formula: String, _ key: String) -> Bool {
        if wholes[formula] == nil {
            wholes[formula] = Set(Engine.wholeSettings(formula).map { $0.lowercased() })
        }
        return wholes[formula]?.contains(key.lowercased()) ?? false
    }

    /// The formula's own value of a setting.
    static func defaultValue(_ formula: String, _ key: String) -> Double? {
        Engine.formulaSettings(formula).first { $0.key.lowercased() == key.lowercased() }.flatMap { Double($0.value) }
    }
}

/// The stretch of numbers a control shows: the usual range and the
/// default with some room around them (and the value, when it lies
/// outside), and the size of a small step.
struct ValueScale: Equatable {
    var lo: Double
    var hi: Double
    var usual: ClosedRange<Double>?
    var def: Double?
    /// a nudge of − / +: about a two-hundredth of the stretch, a round
    /// number
    var step: Double
    /// whole numbers only (the engine would round the others back)
    var whole = false

    init(value: Double, def: Double?, usual: UsualRange?, whole: Bool = false) {
        var points = [Double]()
        if let def { points.append(def) }
        if let usual { points += [usual.lo, usual.hi] }
        if points.isEmpty { points = [value] }
        var (mn, mx) = (points.min()!, points.max()!)
        func pad(_ a: Double, _ b: Double) -> Double {
            let size = max(abs(a), abs(b), 0.5)
            return b - a < size * 0.2 ? size * 0.25 : (b - a) * 0.25
        }
        var p = pad(mn, mx)
        if value < mn - p || value > mx + p {
            // (room for many more steps the same way before the scale
            // has to change again)
            mn = min(mn, value)
            mx = max(mx, value)
            p = max(pad(mn, mx), (mx - mn) * 0.5)
        }
        lo = mn - p
        hi = mx + p
        self.usual = usual.map { $0.lo...$0.hi }
        self.def = def
        self.whole = whole
        step = whole ? 1 : ValueScale.round((hi - lo) / 200)
    }

    var span: Double { hi - lo }

    /// The scale already shown while the value is still on it (and the
    /// usual range and default have not changed), else a new one: the
    /// marks stay put under − / + and the number pad.
    static func steady(_ kept: ValueScale?, _ fresh: ValueScale, _ value: Double) -> ValueScale {
        guard let k = kept, k.usual == fresh.usual, k.def == fresh.def,
              value >= k.lo, value <= k.hi else { return fresh }
        return k
    }

    func fraction(_ v: Double) -> Double { min(max((v - lo) / span, 0), 1) }

    func value(at f: Double) -> Double { tidy(lo + min(max(f, 0), 1) * span) }

    /// In steps of the small step, without a binary tail.
    func tidy(_ v: Double) -> Double {
        if whole { return v.rounded() }
        let q = step / 10
        return Double(String(format: "%.10g", (v / q).rounded() * q)) ?? v
    }

    /// The power of ten at or below `x` (1, 2 or 5 of it with `nice`).
    static func round(_ x: Double, nice: Bool = false) -> Double {
        guard x > 0, x.isFinite else { return 0.01 }
        let p = pow(10, floor(log10(x)))
        guard nice else { return p }
        let m = x / p
        return (m < 1.5 ? 1 : m < 3.5 ? 2 : m < 7.5 ? 5 : 10) * p
    }

    static func text(_ v: Double) -> String {
        v.formatted(.number.precision(.significantDigits(1...6)))
    }
}

extension Studio {
    /// A value is changed on the picture or from five pictures: the panel
    /// steps aside.
    var editingOnPicture: Bool { onPicture != nil || choosing != nil }

    /// A formula value's number in the scene as edited.
    func valueBinding(_ t: ValueTarget) -> Binding<Double> {
        sectionNumber(t.section, t.key)
    }

    /// The target still names a value of the scene (the formula was not
    /// changed or taken away since).
    func isValid(_ t: ValueTarget) -> Bool {
        guard let sec = doc.sections.first(where: { $0.id == t.section }) else { return false }
        return sec["name"] == t.formula && sec[t.key] != nil
    }

    /// The scene's text with one formula value changed (a small picture
    /// of it).
    func text(setting t: ValueTarget, to v: Double) -> String? {
        var d = doc
        guard var sec = d.sections.first(where: { $0.id == t.section }) else { return nil }
        sec[t.key] = SceneText.format(v)
        d.update(sec)
        return d.text
    }

    func scale(for t: ValueTarget, value: Double) -> ValueScale {
        ValueScale(value: value, def: FormulaHelp.defaultValue(t.formula, t.key),
                   usual: ValueRanges.shared.usual(t.formula, t.key),
                   whole: FormulaHelp.isWhole(t.formula, t.key))
    }

    /// "Formula 2 · Amazing Box"
    func place(of t: ValueTarget) -> String {
        let n = (doc.formulas.firstIndex { $0.id == t.section } ?? 0) + 1
        return String(localized: "Formula \(n)") + " · " + t.formula
    }

    func pin(_ t: ValueTarget) {
        pins.removeAll { $0 == t || !isValid($0) }
        pins.append(t)
        if pins.count > 4 { pins.removeFirst() }
    }

    func unpin(_ t: ValueTarget) {
        pins.removeAll { $0 == t }
    }

    func changeOnPicture(_ t: ValueTarget) {
        withAnimation(.snappy) {
            choosing = nil
            onPicture = t
        }
    }

    func chooseFromPictures(_ t: ValueTarget) {
        withAnimation(.snappy) {
            onPicture = nil
            choosing = t
        }
    }
}

// MARK: a row of the Formulas page

/// A formula value: its name and what it does, − / the number / +, a
/// slider with the usual range shaded and the default marked, and the
/// ways to change it on the picture.
struct FormulaValueRow: View {
    let studio: Studio
    let target: ValueTarget

    /// the scale while the slider is held (it must not move under the
    /// finger)
    @State private var frozen: ValueScale?
    /// the scale shown: kept while the value stays on it, so the slider's
    /// marks do not shift with every − / +
    @State private var kept: ValueScale?
    @State private var typing = false

    var body: some View {
        let value = studio.valueBinding(target)
        let scale = frozen ?? ValueScale.steady(kept, studio.scale(for: target, value: value.wrappedValue), value.wrappedValue)
        let atDefault = scale.def.map { abs($0 - value.wrappedValue) <= scale.step / 1000 } ?? true
        // Every part keeps its place and size whatever the value: nothing
        // comes, goes or grows under the finger.
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text(verbatim: target.key).font(.headline).lineLimit(1)
                if let def = scale.def {
                    Text(verbatim: "· " + ValueScale.text(def)).font(.footnote.monospacedDigit())
                        .foregroundStyle(.green).lineLimit(1)
                        .accessibilityLabel(Text("Default"))
                        .accessibilityValue(ValueScale.text(def))
                }
                Spacer(minLength: 4)
                Button { typing = true } label: {
                    Text(ValueScale.text(value.wrappedValue)).monospacedDigit()
                        .lineLimit(1).minimumScaleFactor(0.6)
                        .frame(width: 84)
                }
                .buttonStyle(.bordered)
                .accessibilityLabel(Text(verbatim: target.key))
                .accessibilityValue(ValueScale.text(value.wrappedValue))
                .accessibilityHint("Types the number")
                .popover(isPresented: $typing) {
                    NumberPad(title: Text(verbatim: target.key), value: value.wrappedValue) { v in
                        value.wrappedValue = scale.whole ? v.rounded() : v
                        studio.commit()
                    }
                    .presentationCompactAdaptation(.popover)
                }
                Menu {
                    Button("Change on the picture", systemImage: "arrow.left.and.right.square") { studio.changeOnPicture(target) }
                    Button("Five pictures to choose from", systemImage: "square.grid.3x1.below.line.grid.1x2") {
                        studio.chooseFromPictures(target)
                    }
                    if studio.pins.contains(target) {
                        Button("Unpin from the picture", systemImage: "pin.slash") { studio.unpin(target) }
                    } else {
                        Button("Pin to the picture", systemImage: "pin") { studio.pin(target) }
                    }
                } label: {
                    Image(systemName: "ellipsis.circle").font(.title3).frame(width: 34, height: 34)
                }
                .accessibilityLabel("Change on the picture")
            }
            .buttonBorderShape(.capsule)
            if let about = FormulaHelp.about(target.formula, target.key) {
                BookLabels.view(about).font(.footnote).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 6) {
                Button {
                    value.wrappedValue = scale.tidy(value.wrappedValue - scale.step)
                    studio.commitSoon()
                } label: {
                    Image(systemName: "minus").frame(width: 22, height: 22)
                }
                .buttonRepeatBehavior(.enabled)
                .accessibilityLabel("Less")
                ValueSlider(title: target.key, value: value, scale: scale) { holding in
                    frozen = holding ? scale : nil
                    if !holding { studio.commit() }
                }
                Button {
                    value.wrappedValue = scale.tidy(value.wrappedValue + scale.step)
                    studio.commitSoon()
                } label: {
                    Image(systemName: "plus").frame(width: 22, height: 22)
                }
                .buttonRepeatBehavior(.enabled)
                .accessibilityLabel("More")
                Button {
                    if let def = scale.def {
                        value.wrappedValue = def
                        studio.commit()
                    }
                } label: {
                    Image(systemName: "arrow.uturn.backward").frame(width: 22, height: 22)
                }
                .tint(.green)
                .disabled(atDefault)
                .accessibilityLabel("Back to the default")
            }
            .buttonStyle(.bordered)
            .buttonBorderShape(.capsule)
            // (small to large from left to right in every language, as the
            // finger moves it)
            .environment(\.layoutDirection, .leftToRight)
        }
        .padding(.vertical, 4)
        .onChange(of: scale, initial: true) { _, s in kept = s }
        .task { ValueRanges.shared.load() }
    }
}

/// A slider over a value's stretch: the usual range shaded, the default a
/// green mark. Quick pictures follow the finger (the panel stays), the
/// full one comes when it lifts.
struct ValueSlider: View {
    let title: String
    @Binding var value: Double
    let scale: ValueScale
    /// the finger came down (true) or lifted (false)
    let holding: (Bool) -> Void

    @Environment(Studio.self) private var studio: Studio?

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width
            let x = { (v: Double) -> CGFloat in 12 + CGFloat(scale.fraction(v)) * (w - 24) }
            ZStack(alignment: .leading) {
                Capsule().fill(Color.secondary.opacity(0.3)).frame(height: 4).padding(.horizontal, 12)
                if let u = scale.usual {
                    RoundedRectangle(cornerRadius: 4).fill(Color.accentColor.opacity(0.3))
                        .frame(width: max(6, x(u.upperBound) - x(u.lowerBound)), height: 16)
                        .offset(x: x(u.lowerBound) - (u.upperBound == u.lowerBound ? 3 : 0))
                }
                if let d = scale.def {
                    Rectangle().fill(Color.green).frame(width: 2, height: 24).offset(x: x(d) - 1)
                }
                Circle().fill(.white).shadow(color: .black.opacity(0.4), radius: 2, y: 1)
                    .frame(width: 26, height: 26).offset(x: x(value) - 13)
            }
            .frame(maxHeight: .infinity)
            .overlay(SidewaysDrag(
                began: { holding(true) },
                moved: { px in
                    let v = scale.value(at: Double((px - 12) / max(w - 24, 1)))
                    if v != value {
                        value = v
                        studio?.previewSettings()
                    }
                    studio?.adjusting = Studio.Adjusting(title: LocalizedStringKey(stringLiteral: title),
                                                         value: ValueScale.text(value), fraction: scale.fraction(value))
                },
                ended: {
                    studio?.adjusting = nil
                    holding(false)
                }))
        }
        .frame(height: 34)
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityValue(ValueScale.text(value))
        .accessibilityIdentifier("value-slider")
        .accessibilityAdjustableAction { direction in
            let step = max(scale.span / 50, scale.step)
            value = scale.tidy(value + (direction == .increment ? step : -step))
            holding(false)
        }
    }
}

/// A finger moving sideways, or a tap, with its place from the left: an up
/// and down one is left to the list under it, which scrolls (with SwiftUI's
/// own drag a finger that only scrolled changed the value, and the drag's
/// end was never told when the list took the finger over).
struct SidewaysDrag: UIViewRepresentable {
    let began: () -> Void
    let moved: (CGFloat) -> Void
    /// the finger lifted, or the drag was taken away
    let ended: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.backgroundColor = .clear
        let c = context.coordinator
        let pan = UIPanGestureRecognizer(target: c, action: #selector(Coordinator.pan(_:)))
        pan.maximumNumberOfTouches = 1
        pan.delegate = c
        view.addGestureRecognizer(pan)
        view.addGestureRecognizer(UITapGestureRecognizer(target: c, action: #selector(Coordinator.tap(_:))))
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.drag = self
    }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var drag: SidewaysDrag

        init(_ drag: SidewaysDrag) {
            self.drag = drag
        }

        func gestureRecognizerShouldBegin(_ g: UIGestureRecognizer) -> Bool {
            guard let pan = g as? UIPanGestureRecognizer else { return true }
            let t = pan.translation(in: pan.view)
            return abs(t.x) > abs(t.y)
        }

        @objc func pan(_ g: UIPanGestureRecognizer) {
            switch g.state {
            case .began:
                drag.began()
                drag.moved(g.location(in: g.view).x)
            case .changed:
                drag.moved(g.location(in: g.view).x)
            case .ended, .cancelled, .failed:
                drag.ended()
            default:
                break
            }
        }

        @objc func tap(_ g: UITapGestureRecognizer) {
            guard g.state == .ended else { return }
            drag.began()
            drag.moved(g.location(in: g.view).x)
            drag.ended()
        }
    }
}

/// Digits, ±, ×10 and ÷10 for a value, instead of the keyboard.
struct NumberPad: View {
    let title: Text
    let done: (Double) -> Void
    @State private var text: String
    @Environment(\.dismiss) private var dismiss

    init(title: Text, value: Double, done: @escaping (Double) -> Void) {
        self.title = title
        self.done = done
        _text = State(initialValue: SceneText.format(value))
    }

    private let keys = ["7", "8", "9", "⌫", "4", "5", "6", "±", "1", "2", "3", "×10", "0", ".", "", "÷10"]

    var body: some View {
        VStack(spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                title.foregroundStyle(.secondary)
                Spacer()
                Text(verbatim: text.isEmpty ? "0" : text).font(.largeTitle.monospacedDigit()).lineLimit(1).minimumScaleFactor(0.5)
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 8) {
                ForEach(Array(keys.enumerated()), id: \.offset) { _, k in
                    if k.isEmpty {
                        Color.clear.frame(height: 50)
                    } else {
                        Button { press(k) } label: {
                            Text(verbatim: k).font(k.count > 1 ? .body : .title2).frame(maxWidth: .infinity, minHeight: 50)
                        }
                        .buttonStyle(.bordered)
                        .tint(k.first!.isNumber || k == "." ? Color.primary : Color.accentColor)
                        .accessibilityLabel(label(k))
                    }
                }
            }
            .environment(\.layoutDirection, .leftToRight)
            HStack {
                Button("Cancel", role: .cancel) { dismiss() }
                    .buttonStyle(.bordered).frame(maxWidth: .infinity)
                Button("Done") {
                    if let v = Double(text) { done(v) }
                    dismiss()
                }
                .buttonStyle(.borderedProminent).frame(maxWidth: .infinity)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(width: 300)
    }

    private func label(_ k: String) -> Text {
        switch k {
        case "⌫": Text("Delete")
        case "±": Text("Change the sign")
        case "×10": Text("Times ten")
        case "÷10": Text("A tenth")
        default: Text(verbatim: k)
        }
    }

    private func press(_ k: String) {
        switch k {
        case "⌫":
            text = String(text.dropLast())
        case "±":
            text = text.hasPrefix("-") ? String(text.dropFirst()) : "-" + text
        case "×10", "÷10":
            if let v = Double(text) { text = SceneText.format(Double(String(format: "%.10g", k == "×10" ? v * 10 : v / 10)) ?? v) }
        case ".":
            if !text.contains(".") { text += text.isEmpty || text == "-" ? "0." : "." }
        default:
            text = text == "0" ? k : text == "-0" ? "-" + k : text + k
        }
    }
}

// MARK: on the picture

/// A value changed on the picture: a wide bar along its bottom, dragged
/// anywhere (finer above it), with the default and the usual range on its
/// scale; the panel steps aside meanwhile.
struct ValueBar: View {
    let studio: Studio
    let target: ValueTarget
    let close: () -> Void

    @State private var frozen: ValueScale?
    @State private var kept: ValueScale?
    @State private var lastX: CGFloat?
    /// the value under the finger before rounding (rounded at every move, a
    /// slow fine drag went too far or not far enough)
    @State private var exact: Double?
    @State private var fine = false
    /// the buttons get a line of their own on an iPhone
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// counts the default passed (a tap one feels)
    @State private var crossed = 0

    var body: some View {
        let value = studio.valueBinding(target)
        let scale = frozen ?? ValueScale.steady(kept, studio.scale(for: target, value: value.wrappedValue), value.wrappedValue)
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: studio.place(of: target)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    Text(verbatim: target.key).font(.headline).lineLimit(1)
                }
                Text(ValueScale.text(value.wrappedValue)).font(.title.weight(.semibold).monospacedDigit())
                    .frame(minWidth: 90, alignment: .leading)
                if fine {
                    Text("Fine").font(.caption.weight(.semibold)).padding(.horizontal, 8).padding(.vertical, 3)
                        .background(Color.orange, in: Capsule()).foregroundStyle(.black)
                }
                Spacer(minLength: 0)
                if sizeClass != .compact { buttons(value, scale) }
                Button(action: close) { Text("Done").lineLimit(1).fixedSize() }
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(.capsule)
            }
            if sizeClass == .compact {
                HStack(spacing: 10) { buttons(value, scale) }
            }
            Ruler(scale: scale, value: value.wrappedValue)
                .environment(\.layoutDirection, .leftToRight)
                .frame(height: 58)
                .contentShape(Rectangle())
                .gesture(drag(value, scale))
                .accessibilityElement()
                .accessibilityLabel(Text(verbatim: target.key))
                .accessibilityValue(ValueScale.text(value.wrappedValue))
                .accessibilityAdjustableAction { d in nudge(value, d == .increment ? scale.step * 5 : -scale.step * 5, scale) }
            Text("Drag along the scale; with the finger above it the steps are ten times finer.")
                .font(.caption).foregroundStyle(.secondary)
        }
        .padding(14)
        .frame(maxWidth: 760)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        .shadow(color: .black.opacity(0.35), radius: 14, y: 4)
        .sensoryFeedback(.selection, trigger: crossed)
        .onChange(of: scale, initial: true) { _, s in kept = s }
        .task { ValueRanges.shared.load() }
    }

    /// A step down, a step up, the default.
    private func buttons(_ value: Binding<Double>, _ scale: ValueScale) -> some View {
        Group {
            HStack(spacing: 10) {
                Button { nudge(value, -scale.step, scale) } label: { Image(systemName: "minus").frame(width: 24, height: 24) }
                    .buttonRepeatBehavior(.enabled)
                    .accessibilityLabel("Less")
                Button { nudge(value, scale.step, scale) } label: { Image(systemName: "plus").frame(width: 24, height: 24) }
                    .buttonRepeatBehavior(.enabled)
                    .accessibilityLabel("More")
            }
            .environment(\.layoutDirection, .leftToRight)
            if let def = scale.def {
                Button {
                    value.wrappedValue = def
                    studio.commit()
                } label: {
                    Text("Default").lineLimit(1).fixedSize()
                }
                .disabled(def == value.wrappedValue)
            }
        }
        .buttonStyle(.bordered)
        .buttonBorderShape(.capsule)
    }

    private func nudge(_ value: Binding<Double>, _ d: Double, _ scale: ValueScale) {
        value.wrappedValue = scale.tidy(value.wrappedValue + d)
        studio.commitSoon()
    }

    private func drag(_ value: Binding<Double>, _ scale: ValueScale) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
            .onChanged { g in
                if frozen == nil { frozen = scale }
                let s = frozen ?? scale
                let x = g.location.x
                defer { lastX = x }
                guard let lastX else { return }
                fine = g.location.y < -30
                // the bar's width is the scale's stretch
                let width = max(Ruler.width, 1)
                let old = value.wrappedValue
                var v = (exact ?? old) + Double(x - lastX) / Double(width) * s.span * (fine ? 0.1 : 1)
                v = min(max(v, s.lo), s.hi)
                exact = v
                v = fine && !s.whole ? Double(String(format: "%.10g", (v / (s.step / 10)).rounded() * (s.step / 10))) ?? v : s.tidy(v)
                if v != old {
                    value.wrappedValue = v
                    if let d = s.def, (old - d) * (v - d) < 0 || v == d { crossed += 1 }
                    studio.previewSettings()
                }
            }
            .onEnded { _ in
                lastX = nil
                exact = nil
                fine = false
                frozen = nil
                studio.commit()
            }
    }
}

/// The scale under the value bar: ticks with round numbers, the usual
/// range shaded, the default a green mark, the value a white line.
struct Ruler: View {
    let scale: ValueScale
    let value: Double
    /// the drawn width (the drag measures in it)
    @MainActor static var width: CGFloat = 600

    var body: some View {
        Canvas { ctx, size in
            let w = size.width - 24
            let x = { (v: Double) -> CGFloat in 12 + CGFloat(scale.fraction(v)) * w }
            if let u = scale.usual {
                let r = CGRect(x: x(u.lowerBound) - 3, y: 0, width: max(6, x(u.upperBound) - x(u.lowerBound) + 6), height: 38)
                ctx.fill(Path(roundedRect: r, cornerRadius: 6), with: .color(.accentColor.opacity(0.28)))
            }
            let major = ValueScale.round(scale.span / 6, nice: true)
            let minor = major / 5
            // (counted in ticks: adding them up left 0 as -0.0000000000000001)
            var n = (scale.lo / minor).rounded(.up)
            while n * minor <= scale.hi {
                let t = n * minor
                let isMajor = n.truncatingRemainder(dividingBy: 5) == 0
                let px = x(t)
                ctx.fill(Path(CGRect(x: px - 0.5, y: isMajor ? 4 : 14, width: 1, height: isMajor ? 30 : 14)),
                         with: .color(.secondary))
                if isMajor {
                    ctx.draw(Text(verbatim: ValueScale.text(Double(String(format: "%.10g", t)) ?? t))
                        .font(.caption2).foregroundColor(.secondary), at: CGPoint(x: px, y: 48))
                }
                n += 1
            }
            if let d = scale.def {
                ctx.fill(Path(roundedRect: CGRect(x: x(d) - 1.5, y: -2, width: 3, height: 42), cornerRadius: 1.5), with: .color(.green))
            }
            ctx.fill(Path(roundedRect: CGRect(x: x(value) - 2, y: -6, width: 4, height: 50), cornerRadius: 2), with: .color(.white))
        }
        .background(GeometryReader { g in
            Color.clear.onAppear { Ruler.width = g.size.width - 24 }
                .onChange(of: g.size.width) { Ruler.width = g.size.width - 24 }
        })
    }
}

// MARK: five pictures

/// Small pictures of the scene at five values of one setting, made one
/// after another in the background.
@MainActor
@Observable
final class StripRenderer {
    var pictures: [Int: CGImage] = [:]
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var job: RenderJob?

    func render(_ texts: [(Int, String)], side: Int) {
        stop()
        pictures = [:]
        let job = RenderJob { _, _ in }
        self.job = job
        task = Task { [weak self] in
            for (i, text) in texts {
                if Task.isCancelled { return }
                let image: CGImage? = await Task.detached(priority: .userInitiated) {
                    guard let s = try? FractalScene(text: text) else { return nil }
                    let (w, h) = s.size
                    let k = min(1, Double(side) / Double(max(w, h, 1)))
                    s.resize(width: max(16, Int(Double(w) * k)), height: max(16, Int(Double(h) * k)))
                    return try? job.render(s).image
                }.value
                guard !Task.isCancelled, let self else { return }
                if let image { self.pictures[i] = image }
            }
        }
    }

    func stop() {
        task?.cancel()
        job?.stop()
        task = nil
        job = nil
    }
}

/// Five small pictures around the value: a tap takes one (the scene
/// changes) and five new ones are made around it.
struct ValueStrip: View {
    let studio: Studio
    let target: ValueTarget
    let close: () -> Void

    @State private var renderer = StripRenderer()
    /// the value in the middle and the distance between the pictures
    @State private var centre: Double?
    @State private var stepSize = 1

    var body: some View {
        let current = studio.valueBinding(target).wrappedValue
        let mid = centre ?? current
        let scale = studio.scale(for: target, value: mid)
        let steps: [Double] = scale.whole ? [1, 2, 3]
            : [scale.span / 40, scale.span / 16, scale.span / 6].map { ValueScale.round($0, nice: true) }
        let d = steps[min(stepSize, 2)]
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: studio.place(of: target)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    Text(verbatim: "\(target.key) = \(ValueScale.text(current))").font(.headline.monospacedDigit())
                }
                Spacer(minLength: 0)
                Picker("Step", selection: $stepSize) {
                    ForEach(0..<3, id: \.self) { i in Text(verbatim: "± " + ValueScale.text(steps[i])).tag(i) }
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 260)
                Button("Done", action: close)
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(.capsule)
            }
            HStack(spacing: 8) {
                ForEach(-2...2, id: \.self) { k in
                    let v = scale.tidy(mid + Double(k) * d)
                    Button {
                        guard k != 0 else { return }
                        studio.valueBinding(target).wrappedValue = v
                        studio.commit()
                        centre = v
                    } label: {
                        VStack(spacing: 4) {
                            ZStack {
                                Color.black
                                if let img = renderer.pictures[k] {
                                    Image(decorative: img, scale: 1).resizable().aspectRatio(contentMode: .fit)
                                } else {
                                    ProgressView()
                                }
                            }
                            .aspectRatio(4 / 3, contentMode: .fit)
                            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .stroke(k == 0 ? Color.accentColor : Color.clear, lineWidth: 3))
                            Text(ValueScale.text(v)).font(.caption.monospacedDigit())
                        }
                        .frame(maxWidth: 150)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(verbatim: "\(target.key) \(ValueScale.text(v))"))
                    .accessibilityAddTraits(k == 0 ? .isSelected : [])
                }
            }
            .frame(maxWidth: .infinity)
            Text("Tap the picture you like: it becomes the scene, and five new ones are made around it.")
                .font(.caption).foregroundStyle(.secondary)
        }
        .padding(14)
        .frame(maxWidth: 820)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        .shadow(color: .black.opacity(0.35), radius: 14, y: 4)
        .task(id: "\(mid) \(d) \(target.section) \(target.key)") {
            ValueRanges.shared.load()
            let texts = (-2...2).compactMap { k in
                studio.text(setting: target, to: scale.tidy(mid + Double(k) * d)).map { (k, $0) }
            }
            renderer.render(texts, side: 240)
        }
        .onDisappear { renderer.stop() }
    }
}

// MARK: pinned values

/// A value pinned onto the picture: dragged sideways it changes, without
/// a panel.
struct PinnedValue: View {
    let studio: Studio
    let target: ValueTarget

    @State private var frozen: ValueScale?
    @State private var kept: ValueScale?
    @State private var lastX: CGFloat?
    /// the value under the finger before rounding
    @State private var exact: Double?

    var body: some View {
        let value = studio.valueBinding(target)
        let scale = frozen ?? ValueScale.steady(kept, studio.scale(for: target, value: value.wrappedValue), value.wrappedValue)
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "pin.fill").font(.caption).foregroundStyle(.orange)
                Text(verbatim: target.key).font(.subheadline).foregroundStyle(.secondary)
                Text(ValueScale.text(value.wrappedValue)).font(.title3.weight(.semibold).monospacedDigit())
            }
            ProgressView(value: scale.fraction(value.wrappedValue))
                .environment(\.layoutDirection, .leftToRight)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(minWidth: 170, alignment: .leading)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous)
            .stroke(frozen == nil ? Color.clear : Color.accentColor, lineWidth: 2))
        .onChange(of: scale, initial: true) { _, s in kept = s }
        .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .gesture(DragGesture(minimumDistance: 4).onChanged { g in
            if frozen == nil { frozen = scale }
            let s = frozen ?? scale
            defer { lastX = g.location.x }
            guard let lastX else { return }
            // the whole stretch in about 300 points
            let now = min(max((exact ?? value.wrappedValue) + Double(g.location.x - lastX) / 300.0 * s.span, s.lo), s.hi)
            exact = now
            let v = s.tidy(now)
            if v != value.wrappedValue {
                value.wrappedValue = v
                studio.previewSettings()
            }
        }.onEnded { _ in
            lastX = nil
            exact = nil
            frozen = nil
            studio.commit()
        })
        .contextMenu {
            Button("Change on the picture", systemImage: "arrow.left.and.right.square") { studio.changeOnPicture(target) }
            Button("Unpin from the picture", systemImage: "pin.slash", role: .destructive) { studio.unpin(target) }
        }
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: target.key))
        .accessibilityValue(ValueScale.text(value.wrappedValue))
        .accessibilityAdjustableAction { d in
            value.wrappedValue = scale.tidy(value.wrappedValue + (d == .increment ? scale.span / 50 : -scale.span / 50))
            studio.commitSoon()
        }
    }
}

/// Held, the picture as it was when the scene was opened.
struct CompareButton: View {
    let studio: Studio

    var body: some View {
        Label("Hold to compare", systemImage: "rectangle.split.2x1")
            .font(.subheadline)
            .padding(.horizontal, 16)
            .frame(height: 44)
            .background(studio.comparing ? AnyShapeStyle(Color.orange) : AnyShapeStyle(Material.regularMaterial), in: Capsule())
            .foregroundStyle(studio.comparing ? Color.black : Color.primary)
            .contentShape(Capsule())
            .onLongPressGesture(minimumDuration: 0.01, perform: {}, onPressingChanged: { studio.comparing = $0 })
            .accessibilityAddTraits(.isButton)
            .accessibilityHint("Shows the picture as it was opened while held")
    }
}
