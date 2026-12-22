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
        LogoDisc.forget(key)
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
                    // A disc the logo's ink shows on.
                    Circle().fill(LogoDisc.color(img, key: key, dark: scheme == .dark))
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

/// The disc behind a logo, light and dark, from its pixels (the core's logo.rs `discs`), kept per logo.
enum LogoDisc {
    nonisolated(unsafe) private static var cache: [String: [Bool: Color]] = [:]
    private static let lock = NSLock()

    /// A replaced logo is measured again.
    static func forget(_ key: String) { _ = lock.withLock { cache.removeValue(forKey: key) } }

    static func color(_ img: PlatformImage, key: String, dark: Bool) -> Color {
        if let v = lock.withLock({ cache[key] }) { return v[dark] ?? .white }
        let r = RustCore.call("logoDiscs", ["px": Data(pixels(img)).base64EncodedString(), "premultiplied": true]) ?? [:]
        let v = [true: "dark", false: "light"].mapValues { k in
            let c = (r[k] as? [Double] ?? []).map { $0 / 255 }
            return c.count == 4 ? Color(red: c[0], green: c[1], blue: c[2]).opacity(c[3]) : .white
        }
        lock.withLock { cache[key] = v }
        return v[dark] ?? .white
    }

    /// The logo at 24 × 24, premultiplied RGBA; nothing when it can't be read.
    private static func pixels(_ img: PlatformImage) -> [UInt8] {
        #if os(macOS)
        guard let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return [] }
        #else
        guard let cg = img.cgImage else { return [] }
        #endif
        let n = 24
        var px = [UInt8](repeating: 0, count: n * n * 4)
        guard let ctx = CGContext(data: &px, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                  space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return [] }
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: n, height: n))
        return px
    }
}
