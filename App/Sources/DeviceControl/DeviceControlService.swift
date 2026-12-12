import Foundation
import TetherCore
import TetherPhysical

/// Builds, installs, starts and removes the test runner on a real device. The live one goes
/// through the device's session in the registry; tests use a fake.
@MainActor
protocol DeviceControlService: AnyObject {
    /// The hardware UDID consent is kept by, or nil when the device is not listed.
    func hardwareUDID(of device: DeviceDescriptor) async -> String?
    /// Whether the device is locked now; nil when that cannot be read.
    func isLocked(_ device: DeviceDescriptor) async -> Bool?
    /// Opens a fresh session (which now has the driver, as consent was granted), builds the
    /// runner, starts it and reads the UI tree once. `progress` hears each stage as it begins.
    func setUp(_ device: DeviceDescriptor, progress: @escaping @MainActor (DeviceControlStage) -> Void) async throws
    /// Closes the device's session so the next one follows the consent as it is now: after a
    /// failed or cancelled setup, or after consent was removed.
    func reset(_ device: DeviceDescriptor) async
    /// Stops the driver and removes the runner from the device.
    func remove(_ device: DeviceDescriptor) async throws
}

/// The real thing: the registry's session for the device and the physical-device backend.
@MainActor
final class LiveDeviceControlService: DeviceControlService {
    private let registry: DeviceRegistry
    private let backend: PhysicalDeviceBackend
    private let consent: DriverConsentStore
    /// Tells the device's mirror to pick up the new session, which has (or no longer has) the
    /// driver. Set by `AppModel`.
    var sessionChanged: @MainActor (DeviceID) -> Void = { _ in }

    init(registry: DeviceRegistry, backend: PhysicalDeviceBackend, consent: DriverConsentStore) {
        self.registry = registry
        self.backend = backend
        self.consent = consent
    }

    func hardwareUDID(of device: DeviceDescriptor) async -> String? {
        await backend.hardwareUDID(for: device.id)
    }

    func isLocked(_ device: DeviceDescriptor) async -> Bool? {
        await backend.isLocked(device.id)
    }

    func setUp(_ device: DeviceDescriptor, progress: @escaping @MainActor (DeviceControlStage) -> Void) async throws {
        let sessionChanged = self.sessionChanged
        try await DeviceControlSetup.setUp(
            device, in: registry,
            sessionReplaced: { await sessionChanged(device.id) },
            progress: { stage in await progress(stage) }
        )
    }

    func reset(_ device: DeviceDescriptor) async {
        await DeviceControlSetup.reset(device, in: registry)
        sessionChanged(device.id)
    }

    func remove(_ device: DeviceDescriptor) async throws {
        // Closing the session stops the runner (the session's driver stops with it).
        let sessionChanged = self.sessionChanged
        try await DeviceControlSetup.remove(
            device, in: registry, backend: backend, configuration: consent.configuration(projectURL: nil),
            sessionClosed: { await sessionChanged(device.id) }
        )
    }
}

/// A service that does nothing for real, for tests and the demo: each call waits for `delay` and
/// then succeeds, or throws the next failure in `failures`.
@MainActor
final class FakeDeviceControlService: DeviceControlService {
    var udids: [DeviceID: String] = [:]
    var locked: Bool?
    var failures: [String] = []
    var removeFailure: String?
    var delay: Duration = .zero
    private(set) var calls: [String] = []

    init(udids: [DeviceID: String] = [:]) {
        self.udids = udids
    }

    func hardwareUDID(of device: DeviceDescriptor) async -> String? { udids[device.id] }

    func isLocked(_ device: DeviceDescriptor) async -> Bool? { locked }

    func setUp(_ device: DeviceDescriptor, progress: @escaping @MainActor (DeviceControlStage) -> Void) async throws {
        calls.append("setUp")
        for stage in DeviceControlStage.allCases {
            progress(stage)
            if delay > .zero { try await Task.sleep(for: delay) }
            if stage == .starting, !failures.isEmpty {
                throw DeviceError.operationFailed(failures.removeFirst())
            }
        }
    }

    func reset(_ device: DeviceDescriptor) async { calls.append("reset") }

    func remove(_ device: DeviceDescriptor) async throws {
        calls.append("remove")
        if let removeFailure { throw DeviceError.operationFailed(removeFailure) }
    }
}
