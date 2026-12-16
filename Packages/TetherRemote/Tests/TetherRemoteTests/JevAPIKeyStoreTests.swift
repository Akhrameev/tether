#if os(macOS)
import Testing
import TetherRemoteHost
import TetherRemoteKit

struct JevAPIKeyStoreTests {
    @Test func replacingAndRemovingTheKeyTakesEffectForTheNextRead() async throws {
        let keys = JevAPIKeyStore(temporary: MemorySecureStore())
        #expect(!keys.persistent)
        #expect(try await !keys.hasKey())
        #expect(try await keys.apiKey() == nil)
        try await keys.save("  first-value\n")
        #expect(try await keys.hasKey())
        #expect(try await keys.apiKey() == "first-value")
        try await keys.save("second-value")
        for invalid in ["", " ", "bad key", "bad\r\nheader", String(repeating: "x", count: 4097)] {
            await #expect(throws: RemoteToolRefusal.self) { try await keys.save(invalid) }
        }
        #expect(try await keys.apiKey() == "second-value")
        try await keys.remove()
        #expect(try await !keys.hasKey())
        #expect(try await keys.apiKey() == nil)
    }
}
#endif
