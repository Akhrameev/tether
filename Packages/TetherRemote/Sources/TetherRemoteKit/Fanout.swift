import Foundation
import Synchronization

/// Hands every value to any number of async streams; a new stream starts with the latest value
/// unless it was made with `replaysLatest: false`.
public final class Fanout<Element: Sendable>: Sendable {
    private struct State {
        var latest: Element?
        var continuations: [UUID: AsyncStream<Element>.Continuation] = [:]
        var finished = false
    }

    private let state: Mutex<State>
    private let policy: AsyncStream<Element>.Continuation.BufferingPolicy
    private let replaysLatest: Bool

    /// - Parameter replaysLatest: whether a new stream starts with the latest element. Off for
    ///   events that mean something only when they happen, not a state to catch up on.
    public init(
        initial: Element? = nil,
        buffering policy: AsyncStream<Element>.Continuation.BufferingPolicy = .bufferingNewest(1),
        replaysLatest: Bool = true
    ) {
        state = Mutex(State(latest: initial))
        self.policy = policy
        self.replaysLatest = replaysLatest
    }

    public var latest: Element? { state.withLock { $0.latest } }

    public func send(_ element: Element) {
        let continuations = state.withLock { state -> [AsyncStream<Element>.Continuation] in
            guard !state.finished else { return [] }
            state.latest = element
            return Array(state.continuations.values)
        }
        for continuation in continuations { continuation.yield(element) }
    }

    public func stream() -> AsyncStream<Element> {
        let (stream, continuation) = AsyncStream<Element>.makeStream(bufferingPolicy: policy)
        let id = UUID()
        let (latest, finished) = state.withLock { state -> (Element?, Bool) in
            if !state.finished { state.continuations[id] = continuation }
            return (state.latest, state.finished)
        }
        if replaysLatest, let latest { continuation.yield(latest) }
        if finished {
            continuation.finish()
        } else {
            continuation.onTermination = { [weak self] _ in
                _ = self?.state.withLock { $0.continuations.removeValue(forKey: id) }
            }
        }
        return stream
    }

    public func finish() {
        let continuations = state.withLock { state -> [AsyncStream<Element>.Continuation] in
            state.finished = true
            defer { state.continuations = [:] }
            return Array(state.continuations.values)
        }
        for continuation in continuations { continuation.finish() }
    }
}
