import Synchronization

/// Plays gestures one after another in the order they were queued. Each starts once the one
/// before it has finished, whether that one played or failed, so a gesture begun while another
/// is still playing on the device plays after it instead of interleaving with it.
final class GestureQueue: Sendable {
    private let tail = Mutex<Task<Void, Never>?>(nil)

    /// Queues `body` behind everything queued before and returns its task at once. The order is
    /// the order of the calls, so a caller holding a lock while it queues keeps that order.
    @discardableResult
    func enqueue(_ body: @escaping @Sendable () async throws -> Void) -> Task<Void, any Error> {
        tail.withLock { tail in
            let previous = tail
            let task = Task {
                await previous?.value
                try await body()
            }
            tail = Task { _ = try? await task.value }
            return task
        }
    }
}
