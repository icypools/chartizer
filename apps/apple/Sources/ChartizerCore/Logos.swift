import SwiftUI
import ImageIO

/// A symbol's logo as the core has it (pages.rs `logo`): a company's or coin's image on a disc its ink shows on, a flag, a
/// metal, a letter, or two of them for a formula. The core finds, fetches and keeps the images; what only the system can do
/// is here: decoding one and scaling it down.
struct TickerLogo: View {
    let symbol: String
    var size: CGFloat = 18

    var body: some View {
        let logo = RustCore.answer("logo", ["symbol": symbol])
        // Asked again when its image comes, or changed at its source.
        let _ = [logo, logo.object("a"), logo.object("b")].map { Core.shared.turn("logo/" + $0.key) }
        LogoView(logo: logo, size: size).id(symbol)
    }
}

private struct LogoView: View {
    let logo: [String: Any]
    let size: CGFloat
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        if logo.text("kind") == "pair" {
            // Two smaller logos overlapping diagonally, in the space of one, so spreads line up with the other rows.
            ZStack(alignment: .topLeading) {
                LogoView(logo: logo.object("a"), size: size * 0.68)
                LogoView(logo: logo.object("b"), size: size * 0.68)
                    .overlay(Circle().stroke(Color.windowBackground, lineWidth: 1))
                    .offset(x: size * 0.32, y: size * 0.32)
            }
            .frame(width: size, height: size, alignment: .topLeading)
        } else {
            single.frame(width: size, height: size).clipShape(Circle())
        }
    }

    @ViewBuilder private var single: some View {
        let text = logo.text("text"), tint = Color(hex: logo.text("color"))
        switch logo.text("kind") {
        case "remote":
            if let image = Logo.image(logo.text("png")) {
                ZStack {
                    Circle().fill(disc)
                    Image(platformImage: image).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
                }
            } else { letter(text) }
        case "flag":
            ZStack {
                Circle().fill(Color.secondary.opacity(0.12))
                Text(text).font(.system(size: size * 0.95)).fixedSize().scaleEffect(1.25)
            }
        case "symbol":
            ZStack {
                Circle().fill(tint)
                Image(systemName: logo.text("sf")).font(.system(size: size * 0.5, weight: .semibold)).foregroundStyle(.white)
            }
        case "metal":
            ZStack {
                Circle().fill(LinearGradient(colors: [tint.opacity(0.75), tint], startPoint: .topLeading, endPoint: .bottomTrailing))
                Text(text).font(.system(size: size * 0.42, weight: .bold)).foregroundStyle(.white)
            }
        default: letter(text)
        }
    }

    private var disc: Color {
        let c = logo.numbers(scheme == .dark ? "dark" : "light").map { $0 / 255 }
        return c.count == 4 ? Color(red: c[0], green: c[1], blue: c[2]).opacity(c[3]) : .white
    }

    private func letter(_ l: String) -> some View {
        ZStack {
            Circle().fill(Color.secondary.opacity(0.3))
            Text(l).font(.system(size: size * 0.5, weight: .semibold)).foregroundStyle(.white)
        }
    }
}

enum Logo {
    /// The decoded files, by path: a list that scrolls draws them at once.
    nonisolated(unsafe) private static let decoded: NSCache<NSString, PlatformImage> = { let c = NSCache<NSString, PlatformImage>(); c.countLimit = 600; return c }()

    @MainActor static func image(_ path: String) -> PlatformImage? {
        if let i = decoded.object(forKey: path as NSString) { return i }
        guard !path.isEmpty, let i = PlatformImage(contentsOfFile: path) else { return nil }
        decoded.setObject(i, forKey: path as NSString)
        return i
    }

    /// An image the core fetched ("key", "data"), given back scaled down to "px" with its pixels at "dots" × "dots" for the
    /// disc; without a picture when it doesn't decode (the core tries the next source).
    static func keep(_ v: [String: Any]) {
        var r: [String: Any] = ["key": v.key, "premultiplied": true]
        if let cg = Data(base64Encoded: v.text("data")).flatMap({ scaled($0, v.int("px")) }), let png = png(cg) {
            r["png"] = png.base64EncodedString()
            r["px"] = Data(pixels(cg, v.int("dots"))).base64EncodedString()
        }
        // (An image that changed at its source has the same file.)
        if let path = RustCore.answer("logoKeep", r)["png"] as? String { decoded.removeObject(forKey: path as NSString) }
    }

    private static func scaled(_ data: Data, _ px: Int) -> CGImage? {
        guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let opts: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                     kCGImageSourceThumbnailMaxPixelSize: px,
                                     kCGImageSourceCreateThumbnailWithTransform: true]
        return CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFDictionary)
    }

    private static func png(_ cg: CGImage) -> Data? {
        let out = NSMutableData()
        guard let dst = CGImageDestinationCreateWithData(out, "public.png" as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(dst, cg, nil)
        return CGImageDestinationFinalize(dst) ? out as Data : nil
    }

    /// Premultiplied RGBA.
    private static func pixels(_ cg: CGImage, _ n: Int) -> [UInt8] {
        var px = [UInt8](repeating: 0, count: n * n * 4)
        guard let ctx = CGContext(data: &px, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                  space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return [] }
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: n, height: n))
        return px
    }
}
