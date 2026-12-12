import Foundation
import Synchronization

/// The test runner's Xcode project as Tether carries it (a `DriverProject` folder, with
/// `Driver/TetherDriver.xcodeproj` and the one shared source it reaches in `Sources/`), and the
/// copy in a folder Tether owns that it builds from: xcodebuild writes next to a project, and an
/// app bundle or an installed package must stay unchanged, so it never builds in place. The copy
/// is made again when `version` changes. The Mac app carries the folder in its Resources; the
/// standalone tools carry it beside their `bin` folder.
public struct DriverProjectCopy: Sendable, Equatable {
    /// The `DriverProject` folder Tether carries.
    public let source: URL
    /// The folder Tether copies it to.
    public let destination: URL
    /// The version of what carries the project; a different one replaces the copy.
    public let version: String

    /// The project, relative to the folder.
    public static let projectName = "Driver/TetherDriver.xcodeproj"
    static let stampName = ".tether-version"

    public init(source: URL, destination: URL, version: String) {
        self.source = source
        self.destination = destination
        self.version = version
    }

    /// Whether `folder` holds a driver project to copy.
    public static func isProjectFolder(_ folder: URL) -> Bool {
        FileManager.default.fileExists(atPath: folder.appending(path: projectName).path)
    }

    /// The number of files, their total size and the newest modification date under `folder`:
    /// a development build keeps its version while the runner's sources change, so these count
    /// toward the version too.
    public static func fingerprint(of folder: URL) -> String {
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey, .isRegularFileKey]
        var count = 0
        var bytes = 0
        var newest = Date.distantPast
        let files = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: keys)
        while let url = files?.nextObject() as? URL {
            guard let values = try? url.resourceValues(forKeys: Set(keys)), values.isRegularFile == true else { continue }
            count += 1
            bytes += values.fileSize ?? 0
            newest = max(newest, values.contentModificationDate ?? .distantPast)
        }
        return "\(count)-\(bytes)-\(Int(newest.timeIntervalSince1970))"
    }

    /// The copy's `Driver/TetherDriver.xcodeproj`, copying first when it is missing or from
    /// another version.
    public func prepare() throws -> URL {
        try Self.lock.withLock { _ in
            let project = destination.appending(path: Self.projectName, directoryHint: .isDirectory)
            if isCurrent { return project }
            let manager = FileManager.default
            let parent = destination.deletingLastPathComponent()
            try manager.createDirectory(at: parent, withIntermediateDirectories: true)
            // Copy beside the old one and swap, so a failed copy leaves no half project.
            let staging = parent.appending(path: ".DriverProject-\(UUID().uuidString)", directoryHint: .isDirectory)
            defer { try? manager.removeItem(at: staging) }
            try manager.copyItem(at: source, to: staging)
            try Data(version.utf8).write(to: staging.appending(path: Self.stampName))
            if manager.fileExists(atPath: destination.path) {
                try manager.removeItem(at: destination)
            }
            try manager.moveItem(at: staging, to: destination)
            return project
        }
    }

    /// Whether the copy exists and was made by this version.
    public var isCurrent: Bool {
        let stamp = destination.appending(path: Self.stampName)
        guard
            FileManager.default.fileExists(atPath: destination.appending(path: Self.projectName).path),
            let data = try? Data(contentsOf: stamp)
        else { return false }
        return String(decoding: data, as: UTF8.self) == version
    }

    /// Sessions for two devices may open at once.
    private static let lock = Mutex(())
}
