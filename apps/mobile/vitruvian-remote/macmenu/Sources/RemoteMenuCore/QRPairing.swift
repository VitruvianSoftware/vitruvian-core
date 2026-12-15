// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import CoreImage
import CoreImage.CIFilterBuiltins
import Darwin
import Foundation

/// What a pairing QR code holds, and where it has to point.
///
/// A web link, not a vitruvian-remote:// one: Pixel's camera shows a custom
/// scheme as plain text (Google issue 321657269) but opens any http link. The
/// agent's `/pair` page turns that link into the app's own with one tap.
public enum QRPairing {
    /// The link to encode. `address` is this Mac's Tailscale IPv4 (or local LAN
    /// IPv4 when `allowLan` is enabled). When both Tailscale and LAN addresses are
    /// available and `allowLan` is true, `lan` is appended so the phone can fall
    /// back automatically.
    public static func pageURL(
        address: String,
        code: String,
        lanAddress: String? = nil,
        allowLan: Bool = false,
        name: String? = nil
    ) -> URL? {
        guard PairCode.normalize(code) == code else { return nil }
        let addressOK = isTailscaleIPv4(address) || (allowLan && isPrivateLANIPv4(address))
        guard addressOK else { return nil }
        var urlString = "http://\(address):7411/pair?code=\(code)"
        if allowLan, let lan = lanAddress, isPrivateLANIPv4(lan), lan != address {
            let lanURL = "http://\(lan):7411"
            let unreserved = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
            if let encoded = lanURL.addingPercentEncoding(withAllowedCharacters: unreserved) {
                urlString += "&lan=\(encoded)"
            }
        }
        // The app's own scanner reads the name to say which Mac it is pairing
        // with; the /pair page ignores it and names the Mac itself.
        if let name = name.map(pairName), !name.isEmpty {
            urlString += "&name=\(name)"
        }
        return URL(string: urlString)
    }

    /// The Mac's short hostname, made safe for a link and a label: letters,
    /// digits and dashes, at most 32. Mirrors pair_name() in the agent.
    public static func pairName(_ hostname: String) -> String {
        let short = hostname.split(separator: ".").first.map(String.init) ?? ""
        let kept = short.unicodeScalars.filter {
            ($0.isASCII && CharacterSet.alphanumerics.contains($0)) || $0 == "-"
        }
        return String(String.UnicodeScalarView(kept).prefix(32))
    }

    /// This Mac's name for a pairing QR code.
    public static func thisMacName() -> String {
        pairName(ProcessInfo.processInfo.hostName)
    }

    /// A fresh six-digit code from the system's secure generator.
    public static func newCode() -> String {
        var rng = SystemRandomNumberGenerator()
        return String(format: "%06d", Int.random(in: 0..<1_000_000, using: &rng))
    }

    /// True for 100.64.0.0/10, the range Tailscale assigns from. Mirrors
    /// tailscaleIPv4() in the agent, which listens on exactly this address.
    public static func isTailscaleIPv4(_ s: String) -> Bool {
        let parts = s.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4 else { return false }
        let octets = parts.compactMap { UInt8($0) }
        guard octets.count == 4 else { return false }
        return octets[0] == 100 && (octets[1] & 0xC0) == 64
    }

    /// True for RFC 1918 private LAN IPv4 addresses (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`).
    public static func isPrivateLANIPv4(_ s: String) -> Bool {
        let parts = s.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4 else { return false }
        let octets = parts.compactMap { UInt8($0) }
        guard octets.count == 4 else { return false }
        if octets[0] == 10 { return true }
        if octets[0] == 172 && (16...31).contains(octets[1]) { return true }
        if octets[0] == 192 && octets[1] == 168 { return true }
        return false
    }

    /// This Mac's Tailscale IPv4, read from the interfaces directly, the same
    /// way the agent finds it. Nil when Tailscale is not up.
    public static func tailscaleAddress() -> String? {
        var head: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&head) == 0, let first = head else { return nil }
        defer { freeifaddrs(head) }
        var cursor: UnsafeMutablePointer<ifaddrs>? = first
        while let ifa = cursor {
            defer { cursor = ifa.pointee.ifa_next }
            guard let sa = ifa.pointee.ifa_addr, sa.pointee.sa_family == UInt8(AF_INET) else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            let rc = getnameinfo(sa, socklen_t(sa.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST)
            guard rc == 0 else { continue }
            let text = String(cString: host)
            if isTailscaleIPv4(text) { return text }
        }
        return nil
    }

    /// This Mac's local Wi-Fi / Ethernet LAN IPv4 on `en0` or `en1` (preferring `en0`).
    public static func lanAddress() -> String? {
        var head: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&head) == 0, let first = head else { return nil }
        defer { freeifaddrs(head) }
        var en0Addr: String?
        var en1Addr: String?
        var cursor: UnsafeMutablePointer<ifaddrs>? = first
        while let ifa = cursor {
            defer { cursor = ifa.pointee.ifa_next }
            guard let namePtr = ifa.pointee.ifa_name else { continue }
            let ifName = String(cString: namePtr)
            guard ifName == "en0" || ifName == "en1" else { continue }
            guard let sa = ifa.pointee.ifa_addr, sa.pointee.sa_family == UInt8(AF_INET) else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            let rc = getnameinfo(sa, socklen_t(sa.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST)
            guard rc == 0 else { continue }
            let text = String(cString: host)
            guard isPrivateLANIPv4(text) else { continue }
            if ifName == "en0" && en0Addr == nil {
                en0Addr = text
            } else if ifName == "en1" && en1Addr == nil {
                en1Addr = text
            }
        }
        return en0Addr ?? en1Addr
    }

    /// Renders `text` into a crisp nearest-neighbour scaled QR code PNG.
    public static func pngData(for text: String, scale: CGFloat = 8) -> Data? {
        guard !text.isEmpty, scale >= 1 else { return nil }
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        let context = CIContext()
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        return context.pngRepresentation(of: scaled, format: .RGBA8, colorSpace: colorSpace)
    }

    /// Renders `text` into a `data:image/png;base64,...` URI suitable for a
    /// Protocol 2 `image` block.
    public static func pngDataURL(for text: String, scale: CGFloat = 8) -> String? {
        guard let data = pngData(for: text, scale: scale) else { return nil }
        return "data:image/png;base64,\(data.base64EncodedString())"
    }
}
