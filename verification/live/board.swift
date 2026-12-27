import AppKit
import QuartzCore

// A primary screen can have a nonzero menu bar / Dock inset. The fixture
// must fill the entire captured display, including those insets.
final class BoardWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }
}

// A disposable WindowServer fixture. All screens get a board, including
// a virtual display that may only appear after the RDP connection starts.
final class Board: NSView {
    override var isFlipped: Bool { true }
    var step = 0
    var caret = false
    var cursor: NSRect {
        NSRect(x: bounds.width * (17.0 / 32 - 0.004), y: bounds.height * 0.435,
               width: bounds.width * 0.008, height: bounds.height * 0.03)
    }

    func diagnose() {
        guard let window = window, let screen = window.screen else {
            print("Fixture window has no screen")
            return
        }
        let stroke = window.convertToScreen(convert(cursor, to: nil))
        let x = stroke.midX - screen.frame.minX
        let y = screen.frame.maxY - stroke.midY
        print("Fixture screen=\(screen.frame) visible=\(screen.visibleFrame) scale=\(screen.backingScaleFactor) window=\(window.frame) view=\(bounds) cursor=\(cursor) display top-left relative center=(\(x),\(y))")
        // Render just the synthetic marker and a small border into memory.
        // This offscreen operation neither invalidates the view nor saves an image.
        let area = cursor.insetBy(dx: -3, dy: -3).integral
        guard let rep = bitmapImageRepForCachingDisplay(in: area) else {
            print("Fixture offscreen cache unavailable")
            return
        }
        cacheDisplay(in: area, to: rep)
        var black = 0, white = 0, center = -1
        for y in 0..<rep.pixelsHigh {
            for x in 0..<rep.pixelsWide {
                guard let color = rep.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB) else { continue }
                let brightness = Int((color.redComponent + color.greenComponent + color.blueComponent) * 85)
                if brightness > 192 { white += 1 }
                if brightness < 63 { black += 1 }
                if x == rep.pixelsWide / 2 && y == rep.pixelsHigh / 2 { center = brightness }
            }
        }
        print("Fixture cached marker \(rep.pixelsWide)x\(rep.pixelsHigh) center=\(center) white=\(white) black=\(black) other=\(rep.pixelsWide * rep.pixelsHigh - white - black)")
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.black.setFill()
        bounds.fill()
        NSColor.white.setFill()
        let w = bounds.width / 16
        let h = bounds.height / 10
        for y in -1...10 {
            for x in 0..<16 {
                // The center of this cell stays black until the last stroke.
                if x == 8 && y == 4 { continue }
                let moving = step > 0 && step < 32
                let offset = moving ? CGFloat(step % 8) / 8 : 0
                let phase = moving ? step / 8 : (step == 0 ? 0 : 1)
                if (x + y + phase) % 2 != 0 {
                    NSRect(x: CGFloat(x) * w, y: (CGFloat(y) - offset) * h,
                           width: w, height: h).fill()
                }
            }
        }
        if caret { cursor.fill() }
    }
}

final class Fixture {
    var windows: [NSWindow] = []
    var marks: [NSWindow] = []
    var lastFrames: [NSRect] = []
    var boards: [Board] { windows.compactMap { $0.contentView as? Board } }
    var tick = 0

    func update() {
        let screens = NSScreen.screens
        let frames = screens.map { $0.frame }
        if tick == 0 && frames != lastFrames {
            windows.forEach { $0.orderOut(nil) }
            windows = screens.map { screen in
                let window = BoardWindow(contentRect: screen.frame, styleMask: [.borderless],
                                      backing: .buffered, defer: false)
                window.level = NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1)
                window.isOpaque = true
                window.hasShadow = false
                window.ignoresMouseEvents = true
                window.contentView = Board(frame: NSRect(origin: .zero, size: screen.frame.size))
                window.setFrame(screen.frame, display: true)
                window.orderFrontRegardless()
                window.display()
                return window
            }
            lastFrames = frames
            print("Fixture display sizes", frames.map { $0.size })
            if let size = frames.first?.size {
                try! "\(Int(size.width)) \(Int(size.height))\n".write(toFile: "ready", atomically: true, encoding: .utf8)
            }
        }
        guard !windows.isEmpty, FileManager.default.fileExists(atPath: "scroll") else { return }
        if tick >= 120 { return }
        tick += 1
        if tick <= 32 {
            for board in boards {
                board.step = tick
                board.needsDisplay = true
            }
        } else if tick == 56 {
            // Expose the same white stroke through a tiny borderless window.
            // Unlike an offscreen view cache, ordering the mark is a direct
            // WindowServer operation. Do not invalidate the board underneath.
            for board in boards {
                guard let window = board.window else { continue }
                if ProcessInfo.processInfo.environment["NATIVE_INVALIDATION"] == "true" {
                    board.caret = true
                    board.setNeedsDisplay(board.cursor.insetBy(dx: -1, dy: -1))
                } else {
                    let rect = window.convertToScreen(board.convert(board.cursor, to: nil)).integral
                    let mark = BoardWindow(contentRect: rect, styleMask: [.borderless],
                                           backing: .buffered, defer: false)
                    mark.level = NSWindow.Level(rawValue: window.level.rawValue + 1)
                    mark.hasShadow = false
                    mark.ignoresMouseEvents = true
                    mark.animationBehavior = .none
                    mark.isOpaque = true
                    mark.backgroundColor = .white
                    mark.setFrame(rect, display: true)
                    mark.orderFrontRegardless()
                    marks.append(mark)
                    print("Small WindowServer marker frame=\(mark.frame)")
                }
            }
            print("TRACE board unix=\(Date().timeIntervalSince1970)")
            print("Board committed its final mark at \(Date())")
            try! Data().write(to: URL(fileURLWithPath: "idle"))
            // No further invalidation. A lost final paint stays lost.
        } else if tick == 116 && ProcessInfo.processInfo.environment["PULSE"] == "true" {
            // Force a disjoint change about two seconds later. Leave the mark untouched.
            for board in boards {
                board.step = 0
                board.setNeedsDisplay(NSRect(x: 0, y: 0, width: 24, height: 24))
                board.displayIfNeeded()
            }
            print("TRACE disjoint invalidation unix=\(Date().timeIntervalSince1970)")
        } else if tick == 68 {
            if marks.isEmpty { boards.forEach { $0.diagnose() } }
        }
    }
}

setvbuf(stdout, nil, _IONBF, 0)
let activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .latencyCritical],
                                                    reason: "Render the test board at a consistent pace")
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let fixture = Fixture()
fixture.update()
let timer = Timer.scheduledTimer(withTimeInterval: 0.035, repeats: true) { _ in
    fixture.update()
}
app.run()
