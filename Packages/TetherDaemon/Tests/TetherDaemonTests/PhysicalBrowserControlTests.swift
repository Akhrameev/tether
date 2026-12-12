import Foundation
import Testing
@testable import TetherRemoteClient

/// The simulator the live test drives through the real-device backend, a `TetherTest-` one of the
/// test's own, booted by `Scripts/with-simulator.sh`. Unset, the test does not run.
private let liveSimulator = ProcessInfo.processInfo.environment["TETHER_TEST_PHYSICAL_SIMULATOR"].flatMap { $0.isEmpty ? nil : $0 }

/// A paired browser controls a device opened through the real-device backend, as the page does
/// with a real iPhone: the stream offers touch, and a tap sent as the page sends one (a finger
/// landing and lifting, in normalized coordinates) reaches the device through the input driver
/// and opens a row in Settings.
///
///     UDID=…   # a TetherTest- simulator of your own
///     Scripts/with-simulator.sh $UDID env TETHER_TEST_PHYSICAL_SIMULATOR=$UDID \
///         Scripts/heavy.sh swift test --package-path Packages/TetherDaemon --filter PhysicalBrowserControl
@Suite(.serialized, .enabled(if: liveSimulator != nil))
struct PhysicalBrowserControlTests {
    @Test(.timeLimit(.minutes(15))) func aBrowserTapReachesTheDeviceThroughTheDriver() async throws {
        let udid = try #require(liveSimulator)
        let state = URL(filePath: "/tmp/td-physical-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: state) }
        let daemon = try TestDaemon(
            arguments: ["--physical-simulator", udid, "--web-api-only", "--web-port", "0", "--pair", "--state-dir", state.path],
            demo: false,
            // The driver builds apart from the one the app and other checkouts use.
            environment: ["TETHER_DRIVER_DERIVED_DATA": state.appending(path: "DriverBuild").path]
        )
        let browser = try await pairedBrowser(daemon)
        defer { browser.close() }

        var updates = browser.deviceUpdates().makeAsyncIterator()
        var device: RemoteDevice?
        while device?.state != .booted, let devices = await updates.next() {
            device = devices.first { $0.id.caseInsensitiveCompare(udid) == .orderedSame }
        }
        let id = try #require(device?.id)

        let stream = try await browser.startStream(deviceID: id, maxFPS: 10)
        #expect(stream.info.capabilities.touch, "The stream does not offer touch, so the page would send none.")

        // Settings from its first screen (the home screen's icons have no frames to aim at), and
        // where its General row is, from the screen as text, which starts the driver.
        let launch = try await browser.callTool(
            "launch_app", on: id, argumentsJSON: #"{"bundle_id":"com.apple.Preferences","terminate_running":true}"#
        )
        #expect(!launch.isError, "\(launch.text)")
        var screen: (width: Double, height: Double)?
        var row: [String: Double]?
        for _ in 0..<20 where row == nil {
            try await Task.sleep(for: .milliseconds(500))
            let ui = try await browser.callTool("describe_ui", on: id, argumentsJSON: #"{"format":"json"}"#)
            guard !ui.isError, let tree = try? JSONSerialization.jsonObject(with: Data(ui.text.utf8)) as? [String: Any],
                  let size = tree["screen"] as? [String: Any],
                  let width = size["width"] as? Double, let height = size["height"] as? Double
            else { continue }
            screen = (width, height)
            row = Self.frame(labelled: "General", in: tree["root"])
        }
        let size = try #require(screen, "The screen could not be read as text.")
        let frame = try #require(row, "No General row in Settings.")
        let x = Float((frame["x"]! + frame["width"]! / 2) / size.width)
        let y = Float((frame["y"]! + frame["height"]! / 2) / size.height)

        // A tap as the page sends one.
        browser.sendTouches([RemoteTouch(finger: 0, phase: .began, x: x, y: y)], to: id)
        try await Task.sleep(for: .milliseconds(80))
        browser.sendTouches([RemoteTouch(finger: 0, phase: .ended, x: x, y: y)], to: id)

        // The General pane, whose About row the first screen does not have.
        var opened = false
        for _ in 0..<40 where !opened {
            try await Task.sleep(for: .milliseconds(500))
            let ui = try await browser.callTool("describe_ui", on: id, argumentsJSON: #"{"format":"json"}"#)
            let tree = try? JSONSerialization.jsonObject(with: Data(ui.text.utf8)) as? [String: Any]
            opened = Self.frame(labelled: "About", in: tree?["root"]) != nil
        }
        #expect(opened, "The tap did not open General.\n\(daemon.output)")
        browser.stopStream(stream)
        try await daemon.stop()
    }

    /// The frame of the first element in the tree whose label is `label` and that has an area on
    /// screen (the home screen, for one, lists its icons with empty frames).
    private static func frame(labelled label: String, in node: Any?) -> [String: Double]? {
        guard let node = node as? [String: Any] else { return nil }
        if node["label"] as? String == label, let frame = node["frame"] as? [String: Double],
           (frame["width"] ?? 0) > 0, (frame["height"] ?? 0) > 0 {
            return frame
        }
        for child in node["children"] as? [Any] ?? [] {
            if let found = frame(labelled: label, in: child) { return found }
        }
        return nil
    }
}
