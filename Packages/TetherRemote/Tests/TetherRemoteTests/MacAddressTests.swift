import Foundation
import Network
import Synchronization
import TetherCore
import TetherRemoteFFI
import TetherRemoteKit
import Testing
@testable import TetherRemoteClient

@Suite struct MacAddressTests {
    @Test func theDefaultPortIsTheReleaseAppsCompanionPort() {
        #expect(MacAddress.defaultPort == TetherIdentity.release.remoteCompanionPort)
    }

    @Test func readsWhatAPersonTypes() throws {
        let plain = try #require(MacAddress(typed: " 100.64.0.5 "))
        #expect(plain.host == "100.64.0.5")
        #expect(plain.port == MacAddress.defaultPort)

        #expect(MacAddress(typed: "100.64.0.5:48638")?.port == 48638)
        #expect(MacAddress(typed: "Test-Mac.Example-Tailnet.ts.net", port: "48638")
            == MacAddress(host: "test-mac.example-tailnet.ts.net", port: 48638))
        // The port typed apart wins over one after the host.
        #expect(MacAddress(typed: "100.64.0.5:48637", port: "48638")?.port == 48638)

        let bracketed = try #require(MacAddress(typed: "[fd7a:115c:a1e0::5]:48638"))
        #expect(bracketed.host == "[fd7a:115c:a1e0::5]")
        #expect(bracketed.port == 48638)
        #expect(bracketed.text == "[fd7a:115c:a1e0::5]:48638")
        #expect(MacAddress(typed: "fd7a:115c:a1e0::5") == MacAddress(host: "fd7a:115c:a1e0::5"))
        #expect(MacAddress(typed: "[fd7a:115c:a1e0::5]")?.port == MacAddress.defaultPort)

        for text in ["", "not an address", "100.64.0.5:", "100.64.0.5:port", "[fd7a::5]x", "fe80::1%en0"] {
            #expect(MacAddress(typed: text) == nil, "\(text)")
        }
        #expect(MacAddress(typed: "100.64.0.5", port: "70000") == nil)
        #expect(MacAddress(typed: "100.64.0.5", port: "0") == nil)
    }

    @Test func anEndpointHasNoBrackets() {
        let address = MacAddress(host: "[fd7a:115c:a1e0::5]", port: 48638)
        #expect(address?.endpoint == .hostPort(host: "fd7a:115c:a1e0::5", port: 48638))
        #expect(MacAddress(host: "100.64.0.5")?.endpoint == .hostPort(host: "100.64.0.5", port: 48637))
    }

    @Test func comesFromAHostAndPortEndpointOnly() {
        #expect(MacAddress(NWEndpoint.hostPort(host: "100.64.0.5", port: 48638)) == MacAddress(host: "100.64.0.5", port: 48638))
        #expect(MacAddress(NWEndpoint.hostPort(host: "fd7a:115c:a1e0::5", port: 48638))?.host == "[fd7a:115c:a1e0::5]")
        #expect(MacAddress(NWEndpoint.hostPort(host: "Test-Mac.example-tailnet.ts.net", port: 48638))?.host
            == "test-mac.example-tailnet.ts.net")
        #expect(MacAddress(NWEndpoint.service(name: "Test Mac", type: "_tether._tcp", domain: "local.", interface: nil)) == nil)
        #expect(MacAddress(NWEndpoint.hostPort(host: "fe80::1%lo0", port: 48638)) == nil)
    }

    @Test func triesBonjourFirstThenEachAddressOnce() throws {
        let nearby = NWEndpoint.service(name: "Test Mac", type: "_tether._tcp", domain: "local.", interface: nil)
        let name = try #require(MacAddress(host: "test-mac.example-tailnet.ts.net"))
        let v4 = try #require(MacAddress(host: "100.64.0.5"))
        let upper = try #require(MacAddress(host: "TEST-MAC.example-tailnet.ts.net"))

        #expect(MacEndpoints.candidates(nearby: nearby, addresses: [name, v4], [upper, v4])
            == [nearby, name.endpoint, v4.endpoint])
        #expect(MacEndpoints.candidates(nearby: nil, addresses: [v4], [name]) == [v4.endpoint, name.endpoint])
        #expect(MacEndpoints.candidates(nearby: nil, addresses: []).isEmpty)
    }

    @Test func opensAtTheFirstEndpointThatAnswers() async throws {
        let endpoints: [NWEndpoint] = [.hostPort(host: "100.64.0.5", port: 1), .hostPort(host: "100.64.0.6", port: 1), .hostPort(host: "100.64.0.7", port: 1)]
        let tried = Mutex<[NWEndpoint]>([])

        let opened = try await MacEndpoints.firstThatOpens(endpoints) { endpoint in
            tried.withLock { $0.append(endpoint) }
            // The first is unreachable, the second another Mac: both lead on to the next.
            if endpoint == endpoints[0] { throw RemoteSessionError.timedOut }
            if endpoint == endpoints[1] { throw Rejection.hostMismatch }
            return endpoint
        }
        #expect(opened == endpoints[2])
        #expect(tried.withLock { $0 } == endpoints)
    }

    @Test func stopsAtARefusalFromTheMac() async {
        let endpoints: [NWEndpoint] = [.hostPort(host: "100.64.0.5", port: 1), .hostPort(host: "100.64.0.6", port: 1)]
        let tries = Mutex(0)
        await expectRejection(.wrongCode) {
            _ = try await MacEndpoints.firstThatOpens(endpoints) { _ -> Int in
                tries.withLock { $0 += 1 }
                throw Rejection.wrongCode
            }
        }
        #expect(tries.withLock { $0 } == 1)
    }

    @Test func throwsTheLastErrorOrATimeoutWithNothingToTry() async {
        await #expect(throws: RemoteSessionError.notLocalNetwork) {
            try await MacEndpoints.firstThatOpens([.hostPort(host: "100.64.0.5", port: 1), .hostPort(host: "100.64.0.6", port: 1)]) { endpoint -> Int in
                throw endpoint == .hostPort(host: "100.64.0.5", port: 1) ? RemoteSessionError.timedOut : RemoteSessionError.notLocalNetwork
            }
        }
        await #expect(throws: RemoteSessionError.timedOut) {
            try await MacEndpoints.firstThatOpens([]) { _ -> Int in 0 }
        }
    }
}

@Suite struct PairedMacAddressTests {
    static let host = PairedHost(hostId: "00000000-0000-0000-0000-00000000A001", hostName: "Test Mac", hostPublicKey: Data(repeating: 7, count: 32))

    @Test func aMacStoredWithoutAddressesStillReads() throws {
        let json = #"{"id":"00000000-0000-0000-0000-00000000A001","name":"Test Mac","publicKey":"BwcH","pairedAt":0}"#
        let mac = try JSONDecoder().decode(PairedMac.self, from: Data(json.utf8))
        #expect(mac.name == "Test Mac")
        #expect(mac.lastAddresses.isEmpty)

        var withAddress = mac
        withAddress.lastAddresses = [try #require(MacAddress(host: "100.64.0.5"))]
        let again = try JSONDecoder().decode(PairedMac.self, from: JSONEncoder().encode(withAddress))
        #expect(again == withAddress)
    }

    @Test func keepsTheAddressesTheMacAnsweredAtMostRecentFirst() throws {
        let store = MemorySecureStore()
        let credentials = try ClientCredentials(store: store, deviceName: "Test iPhone")
        let id = Self.host.hostId
        try credentials.remember(Self.host)
        let addresses = (1...8).compactMap { MacAddress(host: "100.64.0.\($0)") }

        // A pairing link's addresses come after those known, each once, up to the limit.
        try credentials.addAddresses([addresses[0], addresses[1]], for: id)
        try credentials.addAddresses([addresses[1], addresses[2]], for: id)
        #expect(credentials.pairedMac(id: id)?.lastAddresses == Array(addresses[0...2]))

        // One a session opened at moves to the front.
        try credentials.remember(addresses[2], for: id)
        #expect(credentials.pairedMac(id: id)?.lastAddresses == [addresses[2], addresses[0], addresses[1]])

        try credentials.addAddresses(addresses, for: id)
        #expect(credentials.pairedMac(id: id)?.lastAddresses.count == MacAddress.maxRemembered)
        try credentials.remember(addresses[7], for: id)
        #expect(credentials.pairedMac(id: id)?.lastAddresses.first == addresses[7])
        #expect(credentials.pairedMac(id: id)?.lastAddresses.count == MacAddress.maxRemembered)

        // Pairing again keeps them, and they are stored.
        try credentials.remember(Self.host)
        #expect(credentials.pairedMac(id: id)?.lastAddresses.first == addresses[7])
        let reread = try ClientCredentials(store: store, deviceName: "Test iPhone")
        #expect(reread.pairedMac(id: id)?.lastAddresses == credentials.pairedMac(id: id)?.lastAddresses)

        // A Mac that is not paired gets none.
        try credentials.addAddresses(addresses, for: "00000000-0000-0000-0000-00000000A002")
        try credentials.remember(addresses[0], for: "00000000-0000-0000-0000-00000000A002")
        #expect(credentials.pairedMacs.count == 1)
    }
}

@Suite(.serialized, .timeLimit(.minutes(1)))
struct RememberedAddressTests {
    @Test func aSessionOpenedAtAnAddressRemembersIt() async throws {
        let loop = try await Loopback()
        let session = try await loop.pair()
        session.close()
        guard case .hostPort(_, let port) = loop.endpoint else { throw TestFailure("not a host and port") }
        #expect(loop.credentials.pairedMac(id: loop.server.hostID)?.lastAddresses
            == [MacAddress(host: "127.0.0.1", port: port.rawValue)].compactMap(\.self))
        #expect(session.mac.lastAddresses.first?.host == "127.0.0.1")
    }
}
