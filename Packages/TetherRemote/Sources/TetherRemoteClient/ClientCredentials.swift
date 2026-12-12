import Foundation
import Synchronization

/// A Mac this device has paired with.
public struct PairedMac: Identifiable, Hashable, Sendable, Codable {
    /// The Mac's stable identifier (its Bonjour TXT `id`).
    public let id: String
    public var name: String
    /// The Mac's long-term public key; a connection to any other key is refused.
    public let publicKey: Data
    public let pairedAt: Date
    /// Where the Mac answered before, or its pairing link said it listens, the most recent
    /// first: tried when Bonjour does not see the Mac, as on a Tailscale tailnet. Empty for a
    /// Mac paired before this was kept.
    public internal(set) var lastAddresses: [MacAddress]

    public init(id: String, name: String, publicKey: Data, pairedAt: Date, lastAddresses: [MacAddress] = []) {
        self.id = id
        self.name = name
        self.publicKey = publicKey
        self.pairedAt = pairedAt
        self.lastAddresses = lastAddresses
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, publicKey, pairedAt, lastAddresses
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decode(String.self, forKey: .name)
        publicKey = try container.decode(Data.self, forKey: .publicKey)
        pairedAt = try container.decode(Date.self, forKey: .pairedAt)
        // Stored by an earlier version without addresses.
        lastAddresses = try container.decodeIfPresent([MacAddress].self, forKey: .lastAddresses) ?? []
    }

    /// The same short rendering of the key the Mac shows.
    public var fingerprint: String { remoteFingerprint(publicKey: publicKey) }

    var pairedHost: PairedHost { PairedHost(hostId: id, hostName: name, hostPublicKey: publicKey) }
}

/// This device's identity and the Macs it trusts, in a secure store (the Keychain in the app).
public final class ClientCredentials: Sendable {
    /// The service the iOS app uses for its Keychain items.
    public static let keychainService = "dev.tether.Tether.ios.remote"
    static let identityAccount = "client-identity"
    static let macsAccount = "paired-macs"

    private struct StoredIdentity: Codable {
        var clientID: String
        var privateKey: Data
        var publicKey: Data
    }

    public let clientID: String
    /// The name the Mac lists this device under.
    public let deviceName: String
    let identity: RemoteKeyPair
    private let store: any RemoteSecureStore
    private let macs: Mutex<[PairedMac]>
    private let updates: Fanout<[PairedMac]>

    /// Loads the identity, making and saving one on first use.
    public init(store: any RemoteSecureStore, deviceName: String) throws {
        self.store = store
        self.deviceName = deviceName
        if let stored = try store.codable(StoredIdentity.self, for: Self.identityAccount) {
            clientID = stored.clientID
            identity = RemoteKeyPair(privateKey: stored.privateKey, publicKey: stored.publicKey)
        } else {
            let keys = remoteGenerateKeypair()
            let id = remoteRandomId()
            try store.setCodable(StoredIdentity(clientID: id, privateKey: keys.privateKey, publicKey: keys.publicKey), for: Self.identityAccount)
            clientID = id
            identity = keys
        }
        let macs = try store.codable([PairedMac].self, for: Self.macsAccount) ?? []
        self.macs = Mutex(macs)
        self.updates = Fanout(initial: macs)
    }

    /// This device's key fingerprint, which the Mac shows next to the device's name.
    public var fingerprint: String { remoteFingerprint(publicKey: identity.publicKey) }

    var config: ClientConfig {
        ClientConfig(clientId: clientID, clientName: deviceName, identity: identity, versions: remoteProtocolVersions())
    }

    public var pairedMacs: [PairedMac] { macs.withLock { $0 } }

    /// The paired Macs now, then every change.
    public func pairedMacUpdates() -> AsyncStream<[PairedMac]> { updates.stream() }

    public func pairedMac(id: String) -> PairedMac? { macs.withLock { $0.first { $0.id == id } } }

    func remember(_ host: PairedHost) throws {
        try update { macs in
            // Pairing again keeps the addresses the Mac answered at before.
            let addresses = macs.first { $0.id == host.hostId }?.lastAddresses ?? []
            macs.removeAll { $0.id == host.hostId }
            macs.append(PairedMac(
                id: host.hostId, name: host.hostName, publicKey: host.hostPublicKey, pairedAt: Date(),
                lastAddresses: addresses
            ))
        }
    }

    /// Notes that a session with a Mac opened at `address`: it goes first in the Mac's list.
    public func remember(_ address: MacAddress, for id: String) throws {
        guard pairedMac(id: id)?.lastAddresses.first != address else { return }
        try update { macs in
            guard let index = macs.firstIndex(where: { $0.id == id }) else { return }
            var addresses = macs[index].lastAddresses
            addresses.removeAll { $0 == address }
            macs[index].lastAddresses = Array(([address] + addresses).prefix(MacAddress.maxRemembered))
        }
    }

    /// Adds addresses a pairing link gave after those the Mac already has, each once.
    public func addAddresses(_ added: [MacAddress], for id: String) throws {
        guard let known = pairedMac(id: id)?.lastAddresses else { return }
        var addresses = known
        for address in added where !addresses.contains(address) {
            addresses.append(address)
        }
        addresses = Array(addresses.prefix(MacAddress.maxRemembered))
        guard addresses != known else { return }
        try update { macs in
            if let index = macs.firstIndex(where: { $0.id == id }) { macs[index].lastAddresses = addresses }
        }
    }

    /// Updates the name a Mac is listed under after it was renamed.
    func rename(_ id: String, to name: String) throws {
        guard pairedMac(id: id)?.name != name else { return }
        try update { macs in
            if let index = macs.firstIndex(where: { $0.id == id }) { macs[index].name = name }
        }
    }

    /// Forgets a Mac. Pairing again needs a new code from it.
    public func forget(_ id: String) throws {
        try update { $0.removeAll { $0.id == id } }
    }

    private func update(_ change: (inout [PairedMac]) -> Void) throws {
        let macs = try self.macs.withLock { macs in
            var next = macs
            change(&next)
            try store.setCodable(next, for: Self.macsAccount)
            macs = next
            return next
        }
        updates.send(macs)
    }
}
