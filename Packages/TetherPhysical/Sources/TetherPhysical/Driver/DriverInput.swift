import CoreGraphics
import Foundation
import TetherCore

/// Turns TetherCore's input vocabulary into driver requests. XCTest plays a gesture only as a
/// whole (an event record with every finger's path), so streamed touches are collected until the
/// last finger lifts and then sent as one `DriverWire.Touch`, with the path and timing they had.
enum DriverInput {
    /// One finger's path, with when each point was reached.
    struct Track: Hashable, Sendable {
        var points: [CGPoint] = []
        var times: [ContinuousClock.Instant] = []
        var ended = false
        var cancelled = false
    }

    /// A gesture for a driver that cannot play a `DriverWire.Touch`: the closest of the public
    /// XCUITest calls.
    enum Gesture: Equatable {
        case tap(CGPoint)
        case press(CGPoint, seconds: Double)
        case drag(DriverWire.Drag)
        case pinch(DriverWire.Pinch)
    }

    /// Below this many points of movement a touch counts as staying in place.
    static let slop = 10.0
    /// The most samples a finger keeps per second. A trackpad reports up to 120 moves a second;
    /// 60 keeps a scroll's curve and speed with half the request.
    static let samplesPerSecond = 60.0
    /// The shortest time a finger stays down. A touch down and lift that arrive together (an
    /// agent's tap, or a click delivered late) would otherwise have no time between them.
    static let shortestTouch = 0.05
    /// How long a finger rests where it touched down before it first moves. A synthesized finger
    /// that jumps away within a frame or two of touching down does not scroll anything (seen on
    /// the iOS 27 simulator with a 150 point flick in 0.08 s); one that rests this long does.
    static let settleTime = 0.05

    // MARK: Recorded touches

    /// The recorded fingers as one gesture, times counted from the first finger down and each
    /// finger thinned to `samplesPerSecond`; nil when a finger was cancelled or nothing touched.
    static func touch(for tracks: [Int: Track]) -> DriverWire.Touch? {
        let fingers = tracks.keys.sorted().compactMap { tracks[$0] }.filter { !$0.points.isEmpty && $0.times.count == $0.points.count }
        guard !fingers.isEmpty, !fingers.contains(where: \.cancelled) else { return nil }
        guard let start = fingers.compactMap(\.times.first).min() else { return nil }
        let wired = fingers.map { track in
            let samples = zip(track.points, track.times).map { point, time in
                DriverWire.Sample(x: point.x, y: point.y, t: seconds(of: time - start))
            }
            return DriverWire.Finger(samples: thinned(samples))
        }
        return DriverWire.Touch(fingers: wired)
    }

    /// `samples` with at most `perSecond` of them a second, keeping the first (the touch down)
    /// and the last (the lift); the lift comes at least `shortestTouch` after the touch down and
    /// after every other sample.
    static func thinned(_ samples: [DriverWire.Sample], perSecond: Double = samplesPerSecond) -> [DriverWire.Sample] {
        guard let first = samples.first, var last = samples.last else { return [] }
        // One sample per 1/perSecond slot of time, the first to arrive in it. (A minimum gap
        // between samples would drop a third of a 120 Hz trackpad's moves to jitter.)
        var kept = [first]
        var slot = 0
        for sample in samples.dropFirst().dropLast() {
            let sampleSlot = Int(((sample.t - first.t) * perSecond).rounded(.down))
            if sampleSlot > slot {
                kept.append(sample)
                slot = sampleSlot
            }
        }
        last.t = max(last.t, first.t + shortestTouch, kept[kept.count - 1].t + 0.001)
        kept.append(last)
        return kept
    }

    /// `touch` with every finger resting `settleTime` on its touch down before it moves: when a
    /// finger's second sample comes sooner, everything after the touch downs starts that much
    /// later. The path, and the speed at which each finger lifts, stay as they were.
    static func settled(_ touch: DriverWire.Touch) -> DriverWire.Touch {
        let shortestRest = touch.fingers.compactMap { finger -> Double? in
            finger.samples.count > 1 ? finger.samples[1].t - finger.samples[0].t : nil
        }.min()
        guard let shortestRest, shortestRest < settleTime else { return touch }
        let delay = settleTime - shortestRest
        var settled = touch
        for index in settled.fingers.indices {
            for sample in settled.fingers[index].samples.indices.dropFirst() {
                settled.fingers[index].samples[sample].t += delay
            }
        }
        return settled
    }

    // MARK: Spacing between gestures

    /// How long after a gesture's last lift the driver answers that it has played (measured on
    /// the iOS 27 simulator: 0.21 to 0.23 s).
    static let answerDelay = 0.22
    /// The longest pause between two gestures that is kept. iOS takes two taps as a double tap
    /// when the second lands within about 0.35 s of the first lifting; a pause kept up to here
    /// stays outside that, and a longer one adds no more lag than this.
    static let longestKeptPause = 0.4

    /// How long to wait before sending a recorded gesture, so that it does not land sooner after
    /// the one before it than the person made it. `gap` is the time between the earlier
    /// gesture's lift and this one's touch down as they were made, nil when there was none;
    /// `sinceAnswer` is how long ago the driver answered for the earlier gesture, nil when it has
    /// not. A gesture sent to an idle device waits for nothing: the pause has passed already.
    static func pauseBeforePlaying(gap: Double?, sinceAnswer: Double?) -> Double {
        guard let gap, let sinceAnswer else { return 0 }
        return max(0, min(max(0, gap), longestKeptPause) - answerDelay - max(0, sinceAnswer))
    }

    // MARK: Gestures made here

    /// A finger down at `point` and up `shortestTouch` later.
    static func tap(at point: CGPoint) -> DriverWire.Touch {
        press(at: point, seconds: shortestTouch)
    }

    static func press(at point: CGPoint, seconds: Double) -> DriverWire.Touch {
        DriverWire.Touch(fingers: [
            DriverWire.Finger(samples: [
                DriverWire.Sample(x: point.x, y: point.y, t: 0),
                DriverWire.Sample(x: point.x, y: point.y, t: max(shortestTouch, seconds)),
            ])
        ])
    }

    /// A finger moving from `start` to `end` at an even speed over `seconds`, sampled
    /// `samplesPerSecond` times a second, resting on `end` for `holdSeconds` before it lifts. A
    /// finger that lifts while still moving flings what it dragged.
    static func swipe(from start: CGPoint, to end: CGPoint, seconds: Double, holdSeconds: Double = 0) -> DriverWire.Touch {
        let seconds = max(shortestTouch, seconds)
        let steps = max(1, Int((seconds * samplesPerSecond).rounded(.up)))
        var samples = (0...steps).map { step in
            let fraction = Double(step) / Double(steps)
            return DriverWire.Sample(
                x: start.x + (end.x - start.x) * fraction,
                y: start.y + (end.y - start.y) * fraction,
                t: seconds * fraction
            )
        }
        if holdSeconds > 0 {
            samples.append(DriverWire.Sample(x: end.x, y: end.y, t: seconds + holdSeconds))
        }
        return DriverWire.Touch(fingers: [DriverWire.Finger(samples: samples)])
    }

    /// Two fingers on either side of `center`, 100 points apart, moving apart (a `scale` above
    /// 1) or together over `seconds`. They rest a moment before lifting, so the content stays at
    /// the new scale instead of flinging on.
    static func pinch(at center: CGPoint, scale: Double, seconds: Double) -> DriverWire.Touch {
        let seconds = max(shortestTouch, seconds)
        let steps = max(1, Int((seconds * samplesPerSecond).rounded(.up)))
        let startHalf = 50.0
        let endHalf = startHalf * max(0.05, scale)
        func finger(_ direction: Double) -> DriverWire.Finger {
            var samples = (0...steps).map { step in
                let fraction = Double(step) / Double(steps)
                let half = startHalf + (endHalf - startHalf) * fraction
                return DriverWire.Sample(x: center.x + direction * half, y: center.y, t: seconds * fraction)
            }
            samples.append(DriverWire.Sample(x: center.x + direction * endHalf, y: center.y, t: seconds + 0.1))
            return DriverWire.Finger(samples: samples)
        }
        return DriverWire.Touch(fingers: [finger(-1), finger(1)])
    }

    // MARK: Falling back to the public calls

    /// The closest public XCUITest gesture, for a driver whose XCTest cannot play `touch`: one
    /// finger becomes a tap, a press or a straight drag; two or more a pinch of the first two.
    static func gesture(for touch: DriverWire.Touch) -> Gesture? {
        let fingers = touch.fingers.filter { !$0.samples.isEmpty }
        guard !fingers.isEmpty else { return nil }
        if fingers.count >= 2 {
            return pinch(fingers[0].samples, fingers[1].samples)
        }
        let samples = fingers[0].samples
        guard let start = samples.first, let end = samples.last else { return nil }
        let seconds = end.t - start.t
        func distance(_ a: DriverWire.Sample, _ b: DriverWire.Sample) -> Double { hypot(b.x - a.x, b.y - a.y) }
        let travelled = samples.map { distance(start, $0) }.max() ?? 0
        if travelled < slop {
            return seconds < 0.5 ? .tap(CGPoint(x: start.x, y: start.y)) : .press(CGPoint(x: start.x, y: start.y), seconds: seconds)
        }
        // Rests before moving and before lifting: the time spent within `slop` of each end.
        let leaving = samples.firstIndex { distance(start, $0) >= slop } ?? samples.count - 1
        let pressSeconds = samples[max(0, leaving - 1)].t - start.t
        let arriving = samples.lastIndex { distance(end, $0) >= slop } ?? 0
        let holdSeconds = end.t - samples[min(samples.count - 1, arriving + 1)].t
        let pathLength = zip(samples, samples.dropFirst()).reduce(0) { $0 + distance($1.0, $1.1) }
        let moveSeconds = max(0.05, seconds - pressSeconds - holdSeconds)
        return .drag(
            DriverWire.Drag(
                points: [DriverWire.Point(x: start.x, y: start.y), DriverWire.Point(x: end.x, y: end.y)],
                pressSeconds: pressSeconds,
                velocity: max(1, pathLength / moveSeconds),
                holdSeconds: holdSeconds
            )
        )
    }

    /// The fallback for recorded tracks; see `gesture(for:)`.
    static func gesture(for tracks: [Int: Track]) -> Gesture? {
        touch(for: tracks).flatMap(gesture(for:))
    }

    static func pinch(_ a: [DriverWire.Sample], _ b: [DriverWire.Sample]) -> Gesture? {
        guard let a0 = a.first, let a1 = a.last, let b0 = b.first, let b1 = b.last else { return nil }
        let startDistance = hypot(b0.x - a0.x, b0.y - a0.y)
        let endDistance = hypot(b1.x - a1.x, b1.y - a1.y)
        guard startDistance > 1, endDistance > 1 else { return nil }
        let scale = endDistance / startDistance
        let seconds = max(0.1, max(a1.t, b1.t) - min(a0.t, b0.t))
        // XCUITest's pinch velocity is in scale factor per second, negative when closing.
        let velocity = (scale - 1) / seconds
        let center = DriverWire.Point(x: (a0.x + b0.x) / 2, y: (a0.y + b0.y) / 2)
        return .pinch(DriverWire.Pinch(point: center, scale: scale, velocity: velocity == 0 ? (scale >= 1 ? 1 : -1) : velocity))
    }

    static func wire(_ point: CGPoint) -> DriverWire.Point {
        DriverWire.Point(x: point.x, y: point.y)
    }

    static func seconds(of duration: Duration) -> Double {
        Double(duration.components.seconds) + Double(duration.components.attoseconds) / 1e18
    }

    // MARK: Keys

    /// The `XCUIKeyboardKey` raw value (or the character) for a HID key.
    static func keyName(_ key: HIDKey) -> String? {
        switch key {
        case .returnKey: return "\r"
        case .escape: return "\u{1B}"
        case .deleteBackward: return "\u{8}"
        case .deleteForward: return "\u{7F}"
        case .tab: return "\t"
        case .space: return " "
        case .upArrow: return "\u{F700}"
        case .downArrow: return "\u{F701}"
        case .leftArrow: return "\u{F702}"
        case .rightArrow: return "\u{F703}"
        case .home: return "\u{F729}"
        case .end: return "\u{F72B}"
        case .pageUp: return "\u{F72C}"
        case .pageDown: return "\u{F72D}"
        default:
            // Letters, digits and symbols: the unshifted character on the US layout.
            for character in "abcdefghijklmnopqrstuvwxyz1234567890-=[]\\;',./`" {
                if USKeyboardLayout.keystroke(for: character)?.key == key { return String(character) }
            }
            return nil
        }
    }

    static func modifierNames(_ modifiers: KeyModifiers) -> [String] {
        var names: [String] = []
        if modifiers.contains(.shift) { names.append("shift") }
        if modifiers.contains(.control) { names.append("control") }
        if modifiers.contains(.option) { names.append("option") }
        if modifiers.contains(.command) { names.append("command") }
        return names
    }

    // MARK: Tree

    static func element(from node: DriverWire.Node) -> UIElement {
        let frame = node.frame.count == 4
            ? CGRect(x: node.frame[0], y: node.frame[1], width: node.frame[2], height: node.frame[3])
            : .zero
        var traits: [String] = []
        if node.isSelected { traits.append("selected") }
        if node.hasFocus { traits.append("focused") }
        return UIElement(
            role: node.role,
            label: node.label ?? node.title,
            value: node.value ?? node.placeholder,
            identifier: node.identifier,
            frame: frame,
            isEnabled: node.isEnabled,
            traits: traits,
            children: node.children.map(element(from:))
        )
    }
}
