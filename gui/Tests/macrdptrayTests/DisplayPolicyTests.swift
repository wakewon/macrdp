import XCTest
@testable import macrdptray

final class DisplayPolicyTests: XCTestCase {
    private let controller = AppController()

    func testImpliedGatherKeepsTheOptionalPreference() {
        let settings = SettingsModel(controller: controller, sample: ["VIRTUAL_DISPLAY": "1"])
        XCTAssertFalse(settings.moveWindows)
        settings.setPrimaryMode("detach")
        XCTAssertTrue(settings.windowMoveRequired)
        XCTAssertTrue(settings.moveWindowsBinding.wrappedValue)
        settings.moveWindowsBinding.wrappedValue = false
        XCTAssertTrue(settings.moveWindows)
        settings.setPrimaryMode("none")
        XCTAssertFalse(settings.moveWindows)
        settings.setBool("MAIN_DISPLAY_WHILE_CONNECTED", true)
        XCTAssertFalse(settings.windowMoveRequired)
        XCTAssertFalse(settings.moveWindows)
        settings.moveWindowsBinding.wrappedValue = true
        XCTAssertTrue(settings.moveWindows)
        settings.moveWindowsBinding.wrappedValue = false
        settings.setBool("MAIN_DISPLAY_WHILE_CONNECTED", false)
        XCTAssertFalse(settings.moveWindows)
        settings.moveWindowsBinding.wrappedValue = true
        settings.setPrimaryMode("detach")
        settings.setPrimaryMode("shield")
        XCTAssertFalse(settings.windowMoveRequired)
        XCTAssertTrue(settings.moveWindows)
        settings.setBool("VIRTUAL_DISPLAY", false)
        XCTAssertFalse(settings.moveWindows)
        XCTAssertFalse(settings.windowMoveRequired)
    }

    func testDetachSettingsSurviveNormalization() {
        let settings = SettingsModel(controller: controller, sample: ["VIRTUAL_DISPLAY": "1", "PRIMARY_MODE": "none"])
        settings.setPrimaryMode("detach")
        XCTAssertTrue(settings.disconnectLockEnabled)
        settings.setBool("AUTO_UNLOCK", true)
        settings.setResolution("1280x720")
        XCTAssertTrue(settings.disconnectLockEnabled)
        XCTAssertTrue(settings.bool("AUTO_UNLOCK"))
    }

    func testReleaseAfterLockRequiresOptInAndResetsWithParent() {
        let settings = SettingsModel(controller: controller, sample: ["VIRTUAL_DISPLAY": "1"])
        for mode in ["detach", "shield", "capture"] {
            settings.setPrimaryMode(mode)
            settings.setBool("LOCK_ON_DISCONNECT", false)
            XCTAssertFalse(settings.disconnectLockEnabled)
            settings.releaseAfterLockBinding.wrappedValue = true
            XCTAssertFalse(settings.releaseAfterLockBinding.wrappedValue)
            settings.setBool("LOCK_ON_DISCONNECT", true)
            XCTAssertFalse(settings.releaseAfterLockBinding.wrappedValue)
            settings.releaseAfterLockBinding.wrappedValue = true
            XCTAssertTrue(settings.releaseAfterLock)
            settings.setBool("LOCK_ON_DISCONNECT", false)
            settings.releaseAfterLockBinding.wrappedValue = true
            XCTAssertFalse(settings.releaseAfterLock)
            settings.setBool("LOCK_ON_DISCONNECT", true)
            XCTAssertFalse(settings.releaseAfterLock)
            settings.releaseAfterLockBinding.wrappedValue = true
            settings.setPrimaryMode("none")
            settings.setPrimaryMode(mode)
            XCTAssertFalse(settings.releaseAfterLock)
        }
    }

    func testLegacyConfigAndNonNumericValuesFollowTheServer() {
        let settings = SettingsModel(controller: controller, sample: [
            "VIRTUAL_DISPLAY": "yes", "CAPTURE_PRIMARY": "on",
            "LOCK_ON_DISCONNECT": "true", "RELEASE_DISPLAY_AFTER_LOCK": "yes"
        ])
        XCTAssertTrue(settings.disconnectLockEnabled)
        XCTAssertTrue(settings.releaseAfterLock)
        settings.setBool("VIRTUAL_DISPLAY", false)
        XCTAssertFalse(settings.releaseAfterLock)
        XCTAssertEqual(settings.draft["RELEASE_DISPLAY_AFTER_LOCK"], "0")
        settings.revert()
        XCTAssertTrue(settings.releaseAfterLock)
        XCTAssertFalse(settings.isDirty)
    }

    func testDailyPresetLocksByDefaultAndRespectsOptOut() {
        let settings = SettingsModel(controller: controller, sample: [:])
        settings.applyRemoteDesktopPreset()
        XCTAssertTrue(settings.windowMoveRequired)
        XCTAssertTrue(settings.disconnectLockEnabled)
        XCTAssertFalse(settings.releaseAfterLock)
        settings.setBool("LOCK_ON_DISCONNECT", false)
        settings.applyRemoteDesktopPreset()
        XCTAssertFalse(settings.disconnectLockEnabled)
        XCTAssertFalse(settings.releaseAfterLock)
    }

    func testMenuMatchesOnlyTheRunningAgentAndPrefersItsNewestOffer() throws {
        let fm = FileManager.default
        let dir = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? fm.removeItem(at: dir) }
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let entries = ["park-123-a.sock", "park-12-b.sock.tmp", "park-12-c.sock", "park-12-d.sock"]
            .map { dir.appendingPathComponent($0) }
        for (index, entry) in entries.enumerated() {
            try Data().write(to: entry)
            try fm.setAttributes([.modificationDate: Date(timeIntervalSince1970: Double(index + 1))],
                                 ofItemAtPath: entry.path)
        }
        XCTAssertNil(AppController.displayOffer(pid: 1, entries: entries))
        XCTAssertEqual(AppController.displayOffer(pid: 123, entries: entries), entries[0])
        XCTAssertEqual(AppController.displayOffer(pid: 12, entries: entries), entries[3])
        XCTAssertNil(AppController.displayOffer(pid: 12, entries: Array(entries.prefix(2))))
    }
}
