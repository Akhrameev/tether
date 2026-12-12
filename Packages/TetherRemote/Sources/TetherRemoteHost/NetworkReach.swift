#if os(macOS)
import Foundation
import Network
import TetherRemoteFFI

/// An IPv4 or IPv6 network: an address with the number of leading bits that name the network.
struct Subnet: Sendable, Equatable {
    /// 4 bytes for IPv4, 16 for IPv6.
    var bytes: [UInt8]
    var prefixLength: Int

    init?(address: String, prefixLength: Int) {
        guard let bytes = Self.bytes(of: address), (0...bytes.count * 8).contains(prefixLength) else { return nil }
        self.bytes = bytes
        self.prefixLength = prefixLength
    }

    /// Whether `address` is in this network. An IPv4-mapped IPv6 address counts as its IPv4 address.
    func contains(_ address: String) -> Bool {
        guard let other = Self.bytes(of: address), other.count == bytes.count else { return false }
        var remaining = prefixLength
        for (mine, theirs) in zip(bytes, other) where remaining > 0 {
            let bits = min(remaining, 8)
            let mask = UInt8(truncatingIfNeeded: 0xFF << (8 - bits))
            if mine & mask != theirs & mask { return false }
            remaining -= bits
        }
        return true
    }

    /// The bytes of an IP address as the host's code writes them: brackets and a zone (`%en0`)
    /// are dropped, and an IPv4-mapped IPv6 address gives its 4 IPv4 bytes.
    static func bytes(of address: String) -> [UInt8]? {
        let trimmed = address.trimmingCharacters(in: CharacterSet(charactersIn: "[] "))
        let host = trimmed.split(separator: "%", maxSplits: 1).first.map(String.init) ?? trimmed
        if let v4 = IPv4Address(host) { return Array(v4.rawValue) }
        if let v6 = IPv6Address(host) {
            if v6.isIPv4Mapped, let v4 = v6.asIPv4 { return Array(v4.rawValue) }
            return Array(v6.rawValue)
        }
        return nil
    }
}

/// Who may reach this Mac's listeners for other machines, and under which names: the page server
/// on the network and the listener iPhones and iPads connect to. The two permissions are apart:
///
/// - the local network (`allowsLocalNetwork`): private, link-local and unique-local addresses
///   (`remoteIsLocalNetworkAddress`), on the same subnet as one of the Mac's interfaces;
/// - Tailscale (`allowsTailscale`): tailnet addresses (`remoteIsTailscaleAddress`), and only on a
///   connection that arrived on one of this Mac's own tailnet addresses, so a network that happens
///   to use the same range (it is the carrier-grade NAT range) gets nothing.
///
/// Loopback is always admitted. Tailnet peers are routed, so a listener that admits them cannot
/// let the system refuse routed peers (`NWParameters.acceptLocalOnly`); `acceptsLocalOnly` says
/// when it can, and the subnet check does that job for local peers when it cannot. None of this
/// is authentication: every client still pairs with a code and proves its key.
struct NetworkReach: Sendable, Equatable {
    var local: LocalNetworkNames
    var tailnet: TailnetNames
    /// The subnets of the Mac's interfaces.
    var subnets: [Subnet]
    var allowsLocalNetwork: Bool
    var allowsTailscale: Bool

    init(
        local: LocalNetworkNames, tailnet: TailnetNames = TailnetNames(), subnets: [Subnet] = [],
        allowsLocalNetwork: Bool, allowsTailscale: Bool
    ) {
        self.local = local
        self.tailnet = tailnet
        self.subnets = subnets
        self.allowsLocalNetwork = allowsLocalNetwork
        self.allowsTailscale = allowsTailscale
    }

    /// The Mac's names and subnets now, with `tailnet` from a `TailnetNameResolver`.
    static func current(
        localHostName: () -> String?, tailnet: TailnetNames, allowsLocalNetwork: Bool, allowsTailscale: Bool
    ) -> NetworkReach {
        let interfaces = LocalNetworkNames.interfaces()
        return NetworkReach(
            local: LocalNetworkNames(localHostName: localHostName(), addresses: interfaces.map(\.address)),
            tailnet: tailnet,
            subnets: interfaces.compactMap(\.subnet),
            allowsLocalNetwork: allowsLocalNetwork, allowsTailscale: allowsTailscale
        )
    }

    /// Whether a listener may leave refusing routed peers to the system.
    var acceptsLocalOnly: Bool { !allowsTailscale }

    /// Whether a peer at `peer` may connect. `localEndpoint` is the address the connection arrived
    /// on, when the system says; without it, a tailnet peer is admitted while this Mac is on a
    /// tailnet.
    func admits(peer: String, localEndpoint: String?) -> Bool {
        if BrowserAccess.isLoopbackAddress(peer) { return true }
        // The tailnet's IPv6 range is unique-local too, so this comes first.
        if remoteIsTailscaleAddress(address: peer) {
            guard allowsTailscale, tailnet.isAvailable else { return false }
            guard let localEndpoint, let arrivedOn = Subnet.bytes(of: localEndpoint) else { return true }
            return tailnet.addresses.contains { Subnet.bytes(of: $0) == arrivedOn }
        }
        guard allowsLocalNetwork, remoteIsLocalNetworkAddress(address: peer) else { return false }
        // The system already refused routed peers.
        if acceptsLocalOnly { return true }
        if let bytes = Subnet.bytes(of: peer), bytes.count == 16, bytes[0] == 0xFE, bytes[1] & 0xC0 == 0x80 { return true }
        return subnets.contains { $0.contains(peer) }
    }

    /// Whether `host` (lower-cased, IPv6 in brackets) is one of this Mac's own names that the
    /// permissions open: the `.local` name and local addresses, the MagicDNS name and tailnet
    /// addresses.
    func answers(to host: String) -> Bool {
        if allowsLocalNetwork, host == local.localHostName || local.addresses.contains(host) { return true }
        if allowsTailscale, host == tailnet.magicDNSName || tailnet.addresses.contains(host) { return true }
        return false
    }

    /// The DNS names the page's certificate is made for: the `.local` name, the MagicDNS name while
    /// Tailscale is allowed, then `localhost`.
    var certificateNames: [String] {
        [local.localHostName, allowsTailscale ? tailnet.magicDNSName : nil, "localhost"].compactMap(\.self)
    }

    /// The page's addresses on the local network, when that is allowed (see
    /// `LocalNetworkNames.pageURLs`).
    func pageURLs(port: UInt16) -> [URL] {
        allowsLocalNetwork ? local.pageURLs(port: port) : []
    }

    /// The page's addresses on the tailnet, when Tailscale is allowed: the MagicDNS name, then the
    /// tailnet IPv4 addresses.
    func tailnetPageURLs(port: UInt16) -> [URL] {
        allowsTailscale ? tailnet.pageURLs(port: port) : []
    }

    /// The addresses a pairing link offers for the listener on `port`, for a device that does not
    /// see the Mac over Bonjour: the MagicDNS name and tailnet addresses while Tailscale is
    /// allowed, then the local IPv4 addresses, at most `remoteMaxPairingAddresses()`.
    func pairingAddresses(port: UInt16) -> [PairingAddress] {
        var hosts: [String] = []
        if allowsTailscale {
            hosts += [tailnet.magicDNSName].compactMap(\.self) + tailnet.addresses
        }
        if allowsLocalNetwork {
            hosts += local.addresses.filter { !$0.hasPrefix("[") && remoteIsLocalNetworkAddress(address: $0) }
        }
        var addresses: [PairingAddress] = []
        for host in hosts {
            guard let address = remotePairingAddress(host: host, port: port), !addresses.contains(address) else { continue }
            addresses.append(address)
        }
        return Array(addresses.prefix(Int(remoteMaxPairingAddresses())))
    }
}
#endif
