import Foundation
import Network

/// A host and port where a Mac's remote control answers, other than through Bonjour: one a pairing
/// link carried, one a person typed, or one a session was opened at before. Bonjour finds a Mac
/// only on the same local network; an address also reaches one on the same Tailscale tailnet.
public struct MacAddress: Hashable, Sendable, Codable {
    /// The port the release Mac app listens on for this app (`TetherIdentity.remoteCompanionPort`),
    /// for an address typed without one.
    public static let defaultPort: UInt16 = 48637
    /// The most addresses kept per Mac, the most recent first.
    public static let maxRemembered = 6

    /// A DNS name (such as the Mac's MagicDNS name, in lowercase), an IPv4 address, or an IPv6
    /// address in brackets, as a pairing link writes it.
    public let host: String
    public let port: UInt16

    /// Nil when `host` is not a host name or an IP address, or `port` is 0.
    public init?(host: String, port: UInt16 = Self.defaultPort) {
        guard let address = remotePairingAddress(host: host, port: port) else { return nil }
        self.init(address)
    }

    /// An address from a pairing link, which is checked when the link is read.
    public init(_ address: PairingAddress) {
        host = address.host
        port = address.port
    }

    /// What a person typed: a host, optionally followed by `:port` (an IPv6 address in brackets
    /// then), and a port typed apart, which wins when given. Nil when it is not an address.
    public init?(typed text: String, port typedPort: String = "") {
        var host = text.trimmingCharacters(in: .whitespaces)
        var port = Self.defaultPort
        if host.hasPrefix("["), let close = host.firstIndex(of: "]") {
            let rest = host[host.index(after: close)...]
            if rest.hasPrefix(":") {
                guard let value = UInt16(rest.dropFirst()) else { return nil }
                port = value
            } else if !rest.isEmpty {
                return nil
            }
            host = String(host[host.index(after: host.startIndex)..<close])
        } else if host.filter({ $0 == ":" }).count == 1, let colon = host.firstIndex(of: ":") {
            guard let value = UInt16(host[host.index(after: colon)...]) else { return nil }
            port = value
            host = String(host[..<colon])
        }
        let typedPort = typedPort.trimmingCharacters(in: .whitespaces)
        if !typedPort.isEmpty {
            guard let value = UInt16(typedPort) else { return nil }
            port = value
        }
        self.init(host: host, port: port)
    }

    public var endpoint: NWEndpoint {
        let bare = host.hasPrefix("[") ? String(host.dropFirst().dropLast()) : host
        return .hostPort(host: NWEndpoint.Host(bare), port: NWEndpoint.Port(rawValue: port) ?? .any)
    }

    /// `host:port`, with an IPv6 address in brackets, as a person would type it.
    public var text: String { remotePairingAddressText(address: PairingAddress(host: host, port: port)) }

    /// The address an endpoint was opened at, when it was a host and port.
    init?(_ endpoint: NWEndpoint) {
        guard case .hostPort(let host, let port) = endpoint else { return nil }
        let name: String = switch host {
        case .name(let name, _): name
        case .ipv4(let address): "\(address)"
        case .ipv6(let address): "\(address)"
        @unknown default: "\(host)"
        }
        // A scoped IPv6 address ("fe80::1%en0") names an interface of this device only.
        guard !name.contains("%") else { return nil }
        self.init(host: name, port: port.rawValue)
    }
}

/// Where to look for a Mac, in the order to try.
public enum MacEndpoints {
    /// Bonjour's endpoint first, when the Mac is nearby; then each address once, in the order
    /// given (a pairing link's, then those remembered).
    public static func candidates(nearby: NWEndpoint?, addresses: [MacAddress]...) -> [NWEndpoint] {
        // Hosts are in one letter case, so equal addresses are the same.
        var seen: [MacAddress] = []
        for address in addresses.joined() where !seen.contains(address) {
            seen.append(address)
        }
        return [nearby].compactMap(\.self) + seen.map(\.endpoint)
    }

    /// Opens a session at each endpoint in turn until one works. A refusal from the Mac (a wrong
    /// code, a device it does not know) ends the tries, since another address reaches the same
    /// Mac; one that reached another Mac (`hostMismatch`) does not. Throws the last error, or
    /// `RemoteSessionError.timedOut` when there is no endpoint at all. Runs `open` in the
    /// caller's isolation.
    public static func firstThatOpens<Value>(
        _ endpoints: [NWEndpoint], isolation: isolated (any Actor)? = #isolation,
        open: (NWEndpoint) async throws -> Value
    ) async throws -> Value {
        var last: any Error = RemoteSessionError.timedOut
        for endpoint in endpoints {
            do {
                return try await open(endpoint)
            } catch let rejection as Rejection where rejection != .hostMismatch {
                throw rejection
            } catch {
                try Task.checkCancellation()
                last = error
            }
        }
        throw last
    }
}
