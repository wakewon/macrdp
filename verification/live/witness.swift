import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import ScreenCaptureKit

// Independent observer on the disposable runner. Inspect one BGRA pixel
// per complete frame in place, without copying or retaining any images.
final class Witness: NSObject, SCStreamOutput, SCStreamDelegate {
    let queue = DispatchQueue(label: "bitmap-witness")
    var capture: SCStream?
    private var frames = 0
    private var previousClass: Int?
    private var previousStatus: Int?
    private var previousPhase: Int?

    func start() async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let display = content.displays.first(where: { $0.displayID == CGMainDisplayID() }) else {
            print("witness error=-2")
            exit(2)
        }
        let filter = SCContentFilter(display: display, excludingWindows: [])
        let config = SCStreamConfiguration()
        config.width = display.width
        config.height = display.height
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        config.queueDepth = 5
        config.showsCursor = false
        let stream = SCStream(filter: filter, configuration: config, delegate: self)
        capture = stream
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        print("witness ready=1 display=\(display.displayID) width=\(display.width) height=\(display.height)")
        try Data().write(to: URL(fileURLWithPath: "witness-ready"), options: .atomic)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        print("witness error=\((error as NSError).code)")
        exit(2)
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
                of type: SCStreamOutputType) {
        guard type == .screen else { return }
        frames += 1
        let time = Date().timeIntervalSince1970
        let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer).seconds
        let scroll = FileManager.default.fileExists(atPath: "scroll") ? 1 : 0
        let idle = FileManager.default.fileExists(atPath: "idle") ? 1 : 0
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false)
            as? [[SCStreamFrameInfo: Any]]
        let status = (attachments?.first?[.status] as? NSNumber)?.intValue ?? -1
        var brightness = -1, x = -1, y = -1
        if (status == SCFrameStatus.complete.rawValue || status == -1),
           let buffer = CMSampleBufferGetImageBuffer(sampleBuffer),
           CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
           CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess {
            defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
            let width = CVPixelBufferGetWidth(buffer), height = CVPixelBufferGetHeight(buffer)
            if width > 0, height > 0, let base = CVPixelBufferGetBaseAddress(buffer) {
                x = width * 17 / 32
                y = height * 9 / 20
                let offset = y * CVPixelBufferGetBytesPerRow(buffer) + x * 4
                let p = base.advanced(by: offset).assumingMemoryBound(to: UInt8.self)
                brightness = (Int(p[0]) + Int(p[1]) + Int(p[2])) / 3
            }
        }
        // Missing/idle samples do not represent a transition back to black.
        let level = brightness < 0 ? -1 : (brightness > 192 ? 1 : (brightness < 63 ? 0 : 2))
        let changed = level >= 0 && level != previousClass
        if changed || previousStatus != status || previousPhase != scroll + idle {
            print("witness unix=\(time) pts=\(pts) frame=\(frames) status=\(status) scroll=\(scroll) idle=\(idle) x=\(x) y=\(y) brightness=\(brightness) from=\(previousClass ?? -1) to=\(level) changed=\(changed ? 1 : 0)")
        }
        if level >= 0 { previousClass = level }
        previousStatus = status
        previousPhase = scroll + idle
    }
}

setvbuf(stdout, nil, _IONBF, 0)
guard ProcessInfo.processInfo.environment["RUNNER_ENVIRONMENT"] == "github-hosted",
      CGPreflightScreenCaptureAccess() else {
    print("witness error=-1")
    exit(2)
}
let witness = Witness()
Task {
    do {
        try await witness.start()
    } catch {
        print("witness error=\((error as NSError).code)")
        exit(2)
    }
}
dispatchMain()
