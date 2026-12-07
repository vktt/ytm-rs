import SwiftUI
import UIKit

enum ArtworkPalette {
    static let fallback: [Color] = [.init(red: 0.18, green: 0.19, blue: 0.27), .black, .init(red: 0.12, green: 0.12, blue: 0.18)]

    static func colors(from image: UIImage) -> [Color] {
        guard let cgImage = image.cgImage else { return fallback }
        let size = 32
        var pixels = [UInt8](repeating: 0, count: size * size * 4)
        let drawn = pixels.withUnsafeMutableBytes { bytes -> Bool in
            guard let context = CGContext(data: bytes.baseAddress, width: size, height: size, bitsPerComponent: 8,
                                          bytesPerRow: size * 4, space: CGColorSpaceCreateDeviceRGB(),
                                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.interpolationQuality = .medium
            context.draw(cgImage, in: CGRect(x: 0, y: 0, width: size, height: size))
            return true
        }
        guard drawn else { return fallback }
        var buckets: [Int: (count: Int, red: Int, green: Int, blue: Int)] = [:]
        for offset in stride(from: 0, to: pixels.count, by: 4) where pixels[offset + 3] > 128 {
            let r = Int(pixels[offset]), g = Int(pixels[offset + 1]), b = Int(pixels[offset + 2])
            let key = (r / 64) * 16 + (g / 64) * 4 + b / 64
            let old = buckets[key] ?? (0, 0, 0, 0)
            buckets[key] = (old.count + 1, old.red + r, old.green + g, old.blue + b)
        }
        let colors = buckets.values.sorted { $0.count > $1.count }.prefix(3).map {
            Color(red: Double($0.red) / Double($0.count * 255), green: Double($0.green) / Double($0.count * 255), blue: Double($0.blue) / Double($0.count * 255))
        }
        return colors.isEmpty ? fallback : colors + Array(fallback.prefix(max(0, 3 - colors.count)))
    }
}
