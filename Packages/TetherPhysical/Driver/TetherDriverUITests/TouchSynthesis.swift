import ObjectiveC
import UIKit
import XCTest

/// Plays a recorded gesture through XCTest's event synthesizer, the layer under `XCUICoordinate`.
///
/// `XCUICoordinate.tap()` and its relatives wait for the app in front to become idle before and
/// after every event, which takes seconds while anything animates, and they reduce a gesture to
/// a tap, a straight drag or a pinch around an element. The synthesizer takes an event record
/// instead: one pointer path per finger, each a touch down, moves and a lift at offsets in
/// seconds from the start. It plays the record as given and calls back when it is done.
///
/// The classes are XCTest's own and not in its headers, so they are reached through the
/// Objective-C runtime and checked once; when one is missing (a future XCTest), `isAvailable` is
/// false and the driver answers `unsupported`, which makes the Mac fall back to the public calls.
/// Checked against Xcode 27.2 with `Tools/objc-probe`.
@MainActor
enum TouchSynthesis {
    /// Whether this XCTest has everything `play` needs.
    static let isAvailable: Bool = {
        guard
            let record = NSClassFromString("XCSynthesizedEventRecord"),
            let path = NSClassFromString("XCPointerEventPath")
        else { return false }
        let recordSelectors = ["initWithName:interfaceOrientation:", "addPointerEventPath:"]
        let pathSelectors = ["initForTouchAtPoint:offset:", "moveToPoint:atOffset:", "liftUpAtOffset:"]
        guard
            recordSelectors.allSatisfy({ class_respondsToSelector(record, NSSelectorFromString($0)) }),
            pathSelectors.allSatisfy({ class_respondsToSelector(path, NSSelectorFromString($0)) }),
            XCUIDevice.shared.responds(to: NSSelectorFromString("eventSynthesizer")),
            let synthesizer = XCUIDevice.shared.value(forKey: "eventSynthesizer") as? NSObject
        else { return false }
        return synthesizer.responds(to: NSSelectorFromString("synthesizeEvent:completion:"))
    }()

    /// Starts playing `touch`; `completion` runs once the device has played it, with the error
    /// XCTest reported, if any. Throws when the synthesizer is missing or the gesture is empty.
    static func play(_ touch: DriverWire.Touch, completion: @escaping @Sendable ((any Error)?) -> Void) throws {
        guard isAvailable,
            let recordClass = NSClassFromString("XCSynthesizedEventRecord"),
            let pathClass = NSClassFromString("XCPointerEventPath"),
            let synthesizer = XCUIDevice.shared.value(forKey: "eventSynthesizer") as? NSObject
        else {
            throw UnsupportedRequest("playing a recorded touch (this XCTest has no event synthesizer)")
        }
        // The record's points are in the portrait interface orientation, the space the Mac sends:
        // XCTest turns them to wherever the interface is. (A record made without an orientation
        // takes the current one, and the same point would land elsewhere in landscape.)
        let record = unsafeBitCast(recordClass, to: EventRecord.Type.self)
            .init(name: "Tether touch", interfaceOrientation: UIInterfaceOrientation.portrait.rawValue)
        for finger in touch.fingers {
            guard let first = finger.samples.first, let last = finger.samples.last else { continue }
            let path = unsafeBitCast(pathClass, to: PointerEventPath.Type.self)
                .init(touchAt: CGPoint(x: first.x, y: first.y), offset: first.t)
            for sample in finger.samples.dropFirst() {
                path.move(to: CGPoint(x: sample.x, y: sample.y), atOffset: sample.t)
            }
            path.liftUp(atOffset: last.t)
            record.addPointerEventPath(path)
        }
        _ = unsafeBitCast(synthesizer, to: EventSynthesizer.self).synthesizeEvent(record) { _, error in
            completion(error)
        }
    }
}

// The private interfaces `play` calls, declared as Objective-C protocols so Swift sends the
// messages with the right types. The classes do not declare these protocols, so they are reached
// with `unsafeBitCast` (an Objective-C protocol type is a bare object pointer) after
// `isAvailable` has checked every selector.

/// `XCSynthesizedEventRecord`: one event made of pointer paths.
@objc private protocol EventRecord: NSObjectProtocol {
    @objc(initWithName:interfaceOrientation:)
    init(name: String, interfaceOrientation: Int)
    @objc(addPointerEventPath:)
    func addPointerEventPath(_ path: PointerEventPath)
}

/// `XCPointerEventPath`: one finger, touching down where it is made.
@objc private protocol PointerEventPath: NSObjectProtocol {
    @objc(initForTouchAtPoint:offset:)
    init(touchAt point: CGPoint, offset: Double)
    @objc(moveToPoint:atOffset:)
    func move(to point: CGPoint, atOffset offset: Double)
    @objc(liftUpAtOffset:)
    func liftUp(atOffset offset: Double)
}

/// `-[XCUIDevice eventSynthesizer]`, which conforms to XCTest's `XCUIEventSynthesizing`.
@objc private protocol EventSynthesizer: NSObjectProtocol {
    @objc(synthesizeEvent:completion:)
    func synthesizeEvent(_ record: EventRecord, completion: @escaping @Sendable (Bool, (any Error)?) -> Void) -> AnyObject?
}
