import AppKit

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
    var lastFrames: [NSRect] = []
    var boards: [Board] { windows.compactMap { $0.contentView as? Board } }
    var tick = 0

    func update() {
        let screens = NSScreen.screens
        let frames = screens.map { $0.frame }
        if tick == 0 && frames != lastFrames {
            windows.forEach { $0.orderOut(nil) }
            windows = screens.map { screen in
                let window = NSWindow(contentRect: screen.frame, styleMask: [.borderless],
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
        if tick >= 56 { return }
        tick += 1
        if tick <= 32 {
            for board in boards {
                board.step = tick
                board.needsDisplay = true
            }
        } else if tick == 56 {
            for board in boards {
                board.caret = true
                board.setNeedsDisplay(board.cursor.insetBy(dx: -1, dy: -1))
                board.displayIfNeeded()
            }
            try! Data().write(to: URL(fileURLWithPath: "idle"))
            // No further invalidation. A lost final paint stays lost.
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let fixture = Fixture()
fixture.update()
let timer = Timer.scheduledTimer(withTimeInterval: 0.035, repeats: true) { _ in
    fixture.update()
}
app.run()
