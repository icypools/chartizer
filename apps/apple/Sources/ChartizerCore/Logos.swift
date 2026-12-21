import SwiftUI
import Combine
import ImageIO

// ticker logos: company logos for stocks/ETFs, coin icons for crypto, flags for bonds and
// country indices, and SF Symbols for commodities. Images are downsampled to 36px and cached on disk by the core
// (chartizer-data logos.rs): a cached logo shows at once and is checked again in the background after a week
// (If-Modified-Since, else the source's bytes compared by hash); only a changed logo is replaced and redrawn
// (`Notification.Name.logoChanged`), and a failed check keeps the old one.

extension Notification.Name {
    /// A logo changed at its source and was replaced: `userInfo["key"]` is its key.
    static let logoChanged = Notification.Name("ChartizerLogoChanged")
}

enum LogoKind: Equatable {
    case remote(key: String, urls: [URL])
    case flag(String)                         // emoji
    case symbol(String, Color)                // SF Symbol on a tinted circle
    case metal(String, Color)                 // "Au" on a metal-colored circle
    case letter(String)
    indirect case pair(LogoKind, LogoKind)    // formulas: first leg, half-overlapped by the second
}

/// Which logo a symbol gets: the core's rule (chartizer_core::logo, "logoKind"), as every shell draws it.
enum LogoResolver {
    static func kind(_ raw: String) -> LogoKind {
        RustCore.call("logoKind", ["symbol": raw]).flatMap(decode) ?? .letter(String(raw.trimmingCharacters(in: .whitespaces).uppercased().prefix(1)))
    }

    private static func decode(_ d: [String: Any]) -> LogoKind? {
        let text = d["text"] as? String ?? ""
        switch d["kind"] as? String {
        case "remote": return .remote(key: d["key"] as? String ?? "", urls: (d["urls"] as? [String] ?? []).compactMap(URL.init(string:)))
        case "flag": return .flag(text)
        case "symbol": return .symbol(d["sf"] as? String ?? "", Color(hex: d["color"] as? String ?? ""))
        case "metal": return .metal(text, Color(hex: d["color"] as? String ?? ""))
        case "letter": return .letter(text)
        case "pair":
            guard let a = (d["a"] as? [String: Any]).flatMap(decode), let b = (d["b"] as? [String: Any]).flatMap(decode) else { return nil }
            return .pair(a, b)
        default: return nil
        }
    }
}

extension Expr {
    /// Symbols in the order they appear (first leg first).
    var orderedSymbols: [String] {
        switch self {
        case .num: return []
        case .sym(let s): return [s]
        case .unary(_, let e): return e.orderedSymbols
        case .bin(_, let a, let b):
            var out = a.orderedSymbols
            for s in b.orderedSymbols where !out.contains(s) { out.append(s) }
            return out
        }
    }
}

/// Fetches, downsamples and caches logos. At most 4 downloads run at a time.
actor LogoStore {
    static let shared = LogoStore()
    private let memory = NSCache<NSString, PlatformImage>()
    private var misses: Set<String> = []
    private var inFlight: [String: Task<PlatformImage?, Never>] = [:]
    private var running = 0
    private var waiters: [CheckedContinuation<Void, Never>] = []

    nonisolated func cached(_ key: String) -> PlatformImage? { LogoMemory.shared.object(forKey: key as NSString) }

    func image(key: String, urls: [URL]) async -> PlatformImage? {
        if let m = memory.object(forKey: key as NSString) { return m }
        if misses.contains(key) { return nil }
        if let t = inFlight[key] { return await t.value }
        let t = Task { await self.loadUncached(key: key, urls: urls) }
        inFlight[key] = t
        let img = await t.value
        inFlight[key] = nil
        if let img { memory.setObject(img, forKey: key as NSString); LogoMemory.shared.setObject(img, forKey: key as NSString) }
        else { misses.insert(key) }
        return img
    }

    /// "Clear Cache": the logos no source had are asked again.
    func forget() { misses.removeAll() }

    private func loadUncached(key: String, urls: [URL]) async -> PlatformImage? {
        let l = (try? await RustData.call("logoLookup", ["key": key])) ?? [:]
        if let p = l["png"] as? String, let d = FileManager.default.contents(atPath: p), let img = PlatformImage(data: d) {
            if (l["due"] as? Bool) == true { Task { await self.recheck(key: key, urls: urls) } }
            return img
        }
        if (l["miss"] as? Bool) == true { return nil }
        await acquire()
        defer { release() }
        if case .new(let img) = await fetch(key: key, urls: urls, check: false) { return img }
        return nil
    }

    private enum Outcome { case new(PlatformImage), unchanged, failed }

    /// The core fetches (from `start`, the next source when an image doesn't decode) and decides; this downsamples
    /// and hands the image back to keep.
    private func fetch(key: String, urls: [URL], check: Bool) async -> Outcome {
        let list = urls.map { (u: URL) -> String in u.absoluteString }
        var start = 0
        while start < list.count {
            let args: [String: Any] = ["key": key, "urls": list, "start": start, "check": check]
            guard let r = try? await RustData.call("logoFetch", args) else { return .failed }
            if r["unchanged"] != nil { return .unchanged }
            guard let b64 = r["new"] as? String, let raw = Data(base64Encoded: b64), let i = (r["index"] as? NSNumber)?.intValue,
                  i < list.count else { return .failed }
            if let small = Self.downsample(raw, px: 36), let img = PlatformImage(data: small) {
                let keep: [String: Any] = ["key": key, "png": small.base64EncodedString(), "hash": (r["hash"] as? String) ?? "", "url": list[i]]
                _ = try? await RustData.call("logoStore", keep)
                return .new(img)
            }
            start = i + 1
        }
        if !check { _ = try? await RustData.call("logoMiss", ["key": key]) }
        return .failed
    }

    /// The background check of a cached logo: a changed one replaces it in memory and on screen.
    private func recheck(key: String, urls: [URL]) async {
        await acquire()
        defer { release() }
        guard case .new(let img) = await fetch(key: key, urls: urls, check: true) else { return }
        memory.setObject(img, forKey: key as NSString)
        LogoInk.forget(key)
        await MainActor.run {
            LogoMemory.shared.setObject(img, forKey: key as NSString)
            NotificationCenter.default.post(name: .logoChanged, object: nil, userInfo: ["key": key])
        }
    }

    private func acquire() async {
        if running < 4 { running += 1; return }
        await withCheckedContinuation { waiters.append($0) }
    }
    private func release() {
        if waiters.isEmpty { running -= 1 } else { waiters.removeFirst().resume() }
    }

    /// Downsamples to `px` on the long side and re-encodes as PNG.
    static func downsample(_ data: Data, px: Int) -> Data? {
        guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let opts: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                     kCGImageSourceThumbnailMaxPixelSize: px,
                                     kCGImageSourceCreateThumbnailWithTransform: true]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary) else { return nil }
        let out = NSMutableData()
        guard let dst = CGImageDestinationCreateWithData(out, "public.png" as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(dst, cg, nil)
        return CGImageDestinationFinalize(dst) ? out as Data : nil
    }
}

/// Main-thread-readable copy of the in-memory cache, so rows that scroll back into view draw immediately.
enum LogoMemory {
    static let shared: NSCache<NSString, PlatformImage> = { let c = NSCache<NSString, PlatformImage>(); c.countLimit = 600; return c }()
}

struct TickerLogo: View {
    let symbol: String
    var size: CGFloat = 18

    var body: some View {
        LogoView(kind: LogoResolver.kind(symbol), size: size).id(symbol)
    }
}

private struct LogoView: View {
    let kind: LogoKind
    let size: CGFloat

    var body: some View {
        switch kind {
        case .pair(let a, let b):
            // Two smaller logos overlapping diagonally, in the space of one, so spreads line up with the other rows.
            ZStack(alignment: .topLeading) {
                LogoView(kind: a, size: size * 0.68)
                LogoView(kind: b, size: size * 0.68)
                    .overlay(Circle().stroke(Color.windowBackground, lineWidth: 1))
                    .offset(x: size * 0.32, y: size * 0.32)
            }
            .frame(width: size, height: size, alignment: .topLeading)
        default:
            single.frame(width: size, height: size).clipShape(Circle())
        }
    }

    @ViewBuilder private var single: some View {
        switch kind {
        case .remote(let key, let urls): RemoteLogo(key: key, urls: urls, size: size)
        case .flag(let e):
            ZStack {
                Circle().fill(Color.secondary.opacity(0.12))
                Text(e).font(.system(size: size * 0.95)).fixedSize().scaleEffect(1.25)
            }
        case .symbol(let name, let tint):
            ZStack {
                Circle().fill(tint)
                Image(systemName: name).font(.system(size: size * 0.5, weight: .semibold)).foregroundStyle(.white)
            }
        case .metal(let text, let tint):
            ZStack {
                Circle().fill(LinearGradient(colors: [tint.opacity(0.75), tint], startPoint: .topLeading, endPoint: .bottomTrailing))
                Text(text).font(.system(size: size * 0.42, weight: .bold)).foregroundStyle(.white)
            }
        case .letter(let l): LetterLogo(letter: l, size: size)
        case .pair: EmptyView()
        }
    }
}

private struct LetterLogo: View {
    let letter: String
    let size: CGFloat
    var body: some View {
        ZStack {
            Circle().fill(Color.secondary.opacity(0.3))
            Text(letter.uppercased()).font(.system(size: size * 0.5, weight: .semibold)).foregroundStyle(.white)
        }
    }
}

private struct RemoteLogo: View {
    let key: String
    let urls: [URL]
    let size: CGFloat
    /// The image together with the key it was loaded for, so a view reused for another symbol never shows the old logo.
    @StateVar private var loaded: (key: String, image: PlatformImage)?
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Group {
            if let img = LogoMemory.shared.object(forKey: key as NSString) ?? (loaded?.key == key ? loaded?.image : nil) {
                ZStack {
                    // Dark themes: no white disc, unless the logo itself is dark ink on transparency (Apple, Uber…),
                    // which would vanish; that keeps a softer light disc.
                    // Light themes: white, unless the logo is light ink on transparency (QQQ's white marks vanished
                    // on it): a dark grey disc then.
                    Circle().fill(LogoInk.disc(dark: scheme == .dark, ink: LogoInk.ink(img, key: key)))
                    Image(platformImage: img).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
                }
            } else {
                LetterLogo(letter: String(key.replacingOccurrences(of: "coin-", with: "").prefix(1)), size: size)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: .logoChanged)) { (n: Notification) in
            // The logo changed at its source: draw the new one.
            if (n.userInfo?["key"] as? String) == key, let m = LogoMemory.shared.object(forKey: key as NSString) { loaded = (key, m) }
        }
        .task(id: key) {
            // Even when the image is already in memory, set it: this view may have drawn its placeholder before another
            // view's load finished, and nothing else would draw it again (the selected symbol showed its letter).
            let k = key
            if let m = LogoMemory.shared.object(forKey: k as NSString) { if loaded?.key != k { loaded = (k, m) }; return }
            if let img = await LogoStore.shared.image(key: k, urls: urls), !Task.isCancelled, k == key { loaded = (k, img) }
        }
    }
}

/// How a ticker logo reads against the disc behind it: dark or light marks on transparency, something in between, or
/// an opaque image (its own background). The same rule as Android's LogoInk.kt and Windows' LogoInk.cs.
enum LogoInk: Equatable {
    case dark, light, mixed, opaque

    nonisolated(unsafe) private static var cache: [String: LogoInk] = [:]
    private static let lock = NSLock()

    /// A replaced logo is measured again.
    static func forget(_ key: String) { _ = lock.withLock { cache.removeValue(forKey: key) } }

    static func ink(_ img: PlatformImage, key: String) -> LogoInk {
        if let v = lock.withLock({ cache[key] }) { return v }
        let v = measure(img)
        lock.withLock { cache[key] = v }
        return v
    }

    /// Whether a logo needs a light disc behind it on dark themes (dark ink, or an opaque image).
    static func isDark(_ img: PlatformImage, key: String) -> Bool {
        let i = ink(img, key: key)
        return i == .dark || i == .opaque
    }

    /// The disc behind a logo. Light themes: white, unless the ink is light (dark grey, #424242). Dark themes: no white
    /// disc, unless the logo is dark ink (or opaque), which would vanish; that keeps a softer light disc.
    static func disc(dark: Bool, ink: LogoInk) -> Color {
        if !dark { return ink == .light ? Color(red: 66 / 255, green: 66 / 255, blue: 66 / 255) : .white }
        return ink == .dark || ink == .opaque ? Color.white.opacity(0.85) : Color.white.opacity(0.08)
    }

    /// Classifies premultiplied RGBA pixels (24 × 24 is plenty).
    static func classify(rgba px: [UInt8]) -> LogoInk {
        var lum = 0.0, weight = 0.0, transparent = 0
        let count = px.count / 4
        for i in stride(from: 0, to: count * 4, by: 4) {
            let a = Double(px[i + 3]) / 255
            if a < 0.1 { transparent += 1; continue }
            let r = Double(px[i]) / 255 / a, g = Double(px[i + 1]) / 255 / a, b = Double(px[i + 2]) / 255 / a
            lum += (0.2126 * r + 0.7152 * g + 0.0722 * b) * a; weight += a
        }
        if transparent < count / 10 { return .opaque }
        guard weight > 0 else { return .mixed }
        let l = lum / weight
        return l < 0.4 ? .dark : l > 0.8 ? .light : .mixed
    }

    private static func measure(_ img: PlatformImage) -> LogoInk {
        #if os(macOS)
        guard let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return .opaque }
        #else
        guard let cg = img.cgImage else { return .opaque }
        #endif
        let n = 24
        var px = [UInt8](repeating: 0, count: n * n * 4)
        guard let ctx = CGContext(data: &px, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                  space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return .opaque }
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: n, height: n))
        return classify(rgba: px)
    }
}
