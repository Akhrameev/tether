import Foundation
import TetherCore
import TetherPhysical

/// The app's copy of the test runner's project: it carries `DriverProject` in its Resources
/// (copied there at build time) and builds from a copy in
/// `~/Library/Application Support/dev.tether.Tether/DriverProject` (the release's), made again
/// when the app's version changes.
extension DriverProjectCopy {
    /// The app's copy, or nil when the bundle carries no project (a test host, the demo).
    static func live(bundle: Bundle = .main) -> DriverProjectCopy? {
        guard let resources = bundle.resourceURL else { return nil }
        let source = resources.appending(path: "DriverProject", directoryHint: .isDirectory)
        guard isProjectFolder(source) else { return nil }
        let short = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        let build = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "0"
        return DriverProjectCopy(
            source: source,
            destination: destination(for: Tether.identity),
            // A development build keeps its version while the runner's sources change, so the
            // sources' sizes and dates count too.
            version: "\(short) (\(build)) \(fingerprint(of: source))"
        )
    }

    /// The folder the project is copied to.
    static func destination(for identity: TetherIdentity, support: URL = .applicationSupportDirectory) -> URL {
        identity.bundleSupportDirectory(base: support).appending(path: "DriverProject", directoryHint: .isDirectory)
    }
}
