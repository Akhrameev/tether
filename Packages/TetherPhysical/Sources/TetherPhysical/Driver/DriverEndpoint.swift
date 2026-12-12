import CoreGraphics
import Foundation
import TetherCore

/// Where a running driver listens and the token it accepts. The CLI keeps one in a file
/// readable only by the user, so `driver tap` can reach the driver `driver start` launched.
public struct DriverEndpoint: Codable, Hashable, Sendable {
    public var host: String
    public var port: UInt16
    public var token: String
    /// The xcodebuild process that hosts the runner.
    public var processID: Int32?

    public init(host: String, port: UInt16, token: String, processID: Int32? = nil) {
        self.host = host
        self.port = port
        self.token = token
        self.processID = processID
    }
}

extension DriverClient {
    public convenience init(endpoint: DriverEndpoint) {
        self.init(host: endpoint.host, port: endpoint.port, token: endpoint.token)
    }

    /// Screen size in points, scale, orientation and OS version, as the runner sees them.
    public func describe() async throws -> String {
        let info = try await info()
        return "\(Int(info.screenSize.width))×\(Int(info.screenSize.height)) pt @\(info.scale)x, \(info.orientation), iOS \(info.systemVersion)\(info.isSimulator ? " (simulator)" : "")"
    }

    // Gestures, played as recorded touches. With `publicCallsOnly`, through the public
    // XCUITest calls a driver falls back to when its XCTest cannot play a recorded touch.

    public func tap(_ point: CGPoint, publicCallsOnly: Bool = false) async throws {
        try await play(DriverInput.tap(at: point), publicCallsOnly: publicCallsOnly)
    }

    public func longPress(_ point: CGPoint, seconds: Double, publicCallsOnly: Bool = false) async throws {
        try await play(DriverInput.press(at: point, seconds: seconds), publicCallsOnly: publicCallsOnly)
    }

    /// A finger moving from `start` to `end` at an even speed over `seconds`, lifting as it
    /// arrives (so a fast one flings).
    public func swipe(from start: CGPoint, to end: CGPoint, seconds: Double, publicCallsOnly: Bool = false) async throws {
        try await play(DriverInput.swipe(from: start, to: end, seconds: seconds), publicCallsOnly: publicCallsOnly)
    }

    /// Two fingers around `point` moving apart (a `scale` above 1) or together over `seconds`.
    public func pinch(at point: CGPoint, scale: Double, seconds: Double = 0.5, publicCallsOnly: Bool = false) async throws {
        try await play(DriverInput.pinch(at: point, scale: scale, seconds: seconds), publicCallsOnly: publicCallsOnly)
    }

    /// Plays a touch written as the driver's JSON: `{"fingers":[{"samples":[{"x":…,"y":…,"t":…}]}]}`,
    /// each finger's samples in points and seconds from the start, the last one where it lifts.
    public func play(touchJSON: Data, publicCallsOnly: Bool = false) async throws {
        let touch = try JSONDecoder().decode(DriverWire.Touch.self, from: touchJSON)
        if let problem = touch.problem { throw DeviceError.operationFailed("The touch cannot be played: \(problem).") }
        try await play(touch, publicCallsOnly: publicCallsOnly)
    }

    private func play(_ touch: DriverWire.Touch, publicCallsOnly: Bool) async throws {
        if publicCallsOnly {
            try await playWithoutSynthesizer(touch)
        } else {
            try await play(touch)
        }
    }

    public func typeText(_ text: String) async throws {
        try await perform(.typeText, DriverWire.TypeText(text: text, bundleID: nil))
    }

    /// `name` is a `HIDKey` name ("return", "escape", "a"…).
    public func key(_ name: String, modifiers: KeyModifiers = []) async throws {
        guard let key = HIDKey(name: name), let wire = DriverInput.keyName(key) else {
            throw DeviceError.unsupported("the key \(name)")
        }
        try await perform(.key, DriverWire.Key(key: wire, modifiers: DriverInput.modifierNames(modifiers), bundleID: nil))
    }

    /// "home", "volumeUp", "volumeDown", "action" or "camera".
    public func pressButton(_ name: String) async throws {
        try await perform(.button, DriverWire.Button(button: name))
    }

    /// The orientation the driver reports, after turning the device to `name` when it is given.
    public func orientation(set name: String? = nil) async throws -> String {
        let result: DriverWire.Orientation =
            if let name {
                try await call(.orientation, DriverWire.Orientation(orientation: name))
            } else {
                try await call(.orientation)
            }
        return result.orientation
    }

    public func foregroundBundleID(candidates: [String] = []) async throws -> String? {
        let result: DriverWire.ForegroundResult = try await call(.foreground, DriverWire.Foreground(candidates: candidates))
        return result.bundleID
    }

    /// The accessibility tree of the foreground app (or `bundleID`) and which app it is.
    public func tree(bundleID: String? = nil, candidates: [String] = []) async throws -> (bundleID: String, root: UIElement) {
        let result: DriverWire.TreeResult = try await call(.tree, DriverWire.Tree(bundleID: bundleID, candidates: candidates))
        return (result.bundleID, DriverInput.element(from: result.root))
    }

    public func screenshotData(jpegQuality: Double? = nil, scale: Double = 1) async throws -> Data {
        try await screenshot(DriverWire.Screenshot(format: jpegQuality == nil ? "png" : "jpeg", quality: jpegQuality ?? 1, scale: scale))
    }

    /// Ends the runner's test, which ends xcodebuild.
    public func shutdown() async throws {
        _ = try await send(.shutdown, body: Data("{}".utf8), timeout: .seconds(5))
    }
}

extension DriverManager {
    /// The endpoint of the running driver, for handing to another process.
    public func endpoint() -> DriverEndpoint? {
        guard let client = runningClient else { return nil }
        return DriverEndpoint(host: client.host, port: client.port, token: client.token, processID: hostProcessID)
    }
}
