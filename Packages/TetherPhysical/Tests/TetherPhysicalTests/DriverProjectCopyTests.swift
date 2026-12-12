import Foundation
import Testing

@testable import TetherPhysical

struct DriverProjectCopyTests {
    private func folder() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appending(path: "DriverProjectCopyTests-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private func makeSource(in root: URL) throws -> URL {
        let source = root.appending(path: "Bundle/DriverProject", directoryHint: .isDirectory)
        let project = source.appending(path: "Driver/TetherDriver.xcodeproj", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: project, withIntermediateDirectories: true)
        try Data("// project".utf8).write(to: project.appending(path: "project.pbxproj"))
        let shared = source.appending(path: "Sources/TetherPhysical/Driver", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: shared, withIntermediateDirectories: true)
        try Data("// wire".utf8).write(to: shared.appending(path: "DriverWire.swift"))
        return source
    }

    @Test func copiesOnceAndRefreshesForANewVersion() throws {
        let root = try folder()
        defer { try? FileManager.default.removeItem(at: root) }
        let source = try makeSource(in: root)
        let destination = root.appending(path: "Support/DriverProject", directoryHint: .isDirectory)
        let copy = DriverProjectCopy(source: source, destination: destination, version: "1.0 (1)")
        #expect(!copy.isCurrent)

        let project = try copy.prepare()
        #expect(project.path(percentEncoded: false).hasSuffix("Support/DriverProject/Driver/TetherDriver.xcodeproj/"))
        #expect(FileManager.default.fileExists(atPath: project.appending(path: "project.pbxproj").path))
        #expect(FileManager.default.fileExists(atPath: destination.appending(path: "Sources/TetherPhysical/Driver/DriverWire.swift").path))
        #expect(copy.isCurrent)

        // xcodebuild leaves files next to the project; the same version keeps the copy as it is.
        let leftover = destination.appending(path: "Driver/build-marker")
        try Data().write(to: leftover)
        _ = try copy.prepare()
        #expect(FileManager.default.fileExists(atPath: leftover.path))

        // A new version of the app replaces it.
        let newer = DriverProjectCopy(source: source, destination: destination, version: "1.1 (2)")
        #expect(!newer.isCurrent)
        _ = try newer.prepare()
        #expect(!FileManager.default.fileExists(atPath: leftover.path))
        #expect(newer.isCurrent)
        // Nothing is left from staging.
        let siblings = try FileManager.default.contentsOfDirectory(atPath: destination.deletingLastPathComponent().path)
        #expect(siblings == ["DriverProject"])
    }

    @Test func fingerprintChangesWithTheSources() throws {
        let root = try folder()
        defer { try? FileManager.default.removeItem(at: root) }
        let source = try makeSource(in: root)
        let before = DriverProjectCopy.fingerprint(of: source)
        try Data("// project, changed".utf8).write(to: source.appending(path: "Driver/TetherDriver.xcodeproj/project.pbxproj"))
        #expect(DriverProjectCopy.fingerprint(of: source) != before)
    }
}
