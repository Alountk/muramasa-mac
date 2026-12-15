// Makes the app's icon (crates/player/assets/app-icon.png) from the logo (icon.png): the logo cropped to what is
// drawn, large, on a white rounded square the size macOS icons have (824 of 1024, the rest transparent), so that the
// system does not put its own grey frame around a picture that does not fill the square.
//
//   swift scripts/make-app-icon.swift
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let dir = "crates/player/assets/"
guard let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: dir + "icon.png") as CFURL, nil),
    let logo = CGImageSourceCreateImageAtIndex(src, 0, nil)
else { fatalError("cannot read icon.png") }

// The box of what is not white.
let (w, h) = (logo.width, logo.height)
var pixels = [UInt8](repeating: 0, count: w * h * 4)
let space = CGColorSpaceCreateDeviceRGB()
let read = CGContext(
    data: &pixels, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: space,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
// On white, so that what is see-through counts as paper.
read.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
read.fill(CGRect(x: 0, y: 0, width: w, height: h))
read.draw(logo, in: CGRect(x: 0, y: 0, width: w, height: h))
var (minX, minY, maxX, maxY) = (w, h, 0, 0)
for y in 0..<h {
    for x in 0..<w {
        let i = (y * w + x) * 4
        if pixels[i] < 225 || pixels[i + 1] < 225 || pixels[i + 2] < 225 {
            minX = min(minX, x); maxX = max(maxX, x); minY = min(minY, y); maxY = max(maxY, y)
        }
    }
}
let box = CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1)
guard let crop = logo.cropping(to: box) else { fatalError("cannot crop") }

let size = 1024.0, tile = 824.0, margin = (size - tile) / 2
let out = CGContext(
    data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0, space: space,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
let square = CGRect(x: margin, y: margin, width: tile, height: tile)
let shape = CGPath(roundedRect: square, cornerWidth: 185, cornerHeight: 185, transform: nil)
out.addPath(shape)
out.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
out.fillPath()
// The logo fills the width of the tile, less a little air, and sits in the middle.
let across = tile * 0.9
let scale = across / box.width
let (dw, dh) = (box.width * scale, box.height * scale)
out.saveGState()
out.addPath(shape)
out.clip()
out.draw(crop, in: CGRect(x: (size - dw) / 2, y: (size - dh) / 2, width: dw, height: dh))
out.restoreGState()

let url = URL(fileURLWithPath: dir + "app-icon.png") as CFURL
let dest = CGImageDestinationCreateWithURL(url, UTType.png.identifier as CFString, 1, nil)!
CGImageDestinationAddImage(dest, out.makeImage()!, nil)
guard CGImageDestinationFinalize(dest) else { fatalError("cannot write") }
