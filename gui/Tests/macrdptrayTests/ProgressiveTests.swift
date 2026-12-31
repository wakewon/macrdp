import XCTest
@testable import macrdptray

final class ProgressiveTests: XCTestCase {
    func testMotionPreferenceSurvivesIncompatibleVideoModes() {
        let controller = AppController()
        let model = SettingsModel(controller: controller, sample: ["ENABLE_H264": "1"])
        XCTAssertTrue(model.motionBinding.wrappedValue)
        XCTAssertFalse(model.isDirty)
        model.motionBinding.wrappedValue = false
        model.setBool("ENABLE_H264", false)
        model.motionBinding.wrappedValue = true
        XCTAssertEqual(model.draft["PROGRESSIVE_MOTION"], "0")
        model.setBool("ENABLE_H264", true)
        XCTAssertFalse(model.motionBinding.wrappedValue)
        model.motionBinding.wrappedValue = true
        model.setBool("CAPTURE_NV12", true)
        XCTAssertFalse(model.motionBinding.wrappedValue)
        model.setBool("CAPTURE_NV12", false)
        XCTAssertTrue(model.motionBinding.wrappedValue)
    }

    func testDailyDefaultAndSavedPreferenceSurviveTemporaryExclusion() {
        let controller = AppController()
        let model = SettingsModel(controller: controller, sample: ["ENABLE_UDP_MULTITRANSPORT": "1"])
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
        XCTAssertFalse(model.isDirty)
        model.progressiveBinding.wrappedValue = false
        XCTAssertFalse(model.progressiveBinding.wrappedValue)
        model.progressiveBinding.wrappedValue = true
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
        model.setBool("UDP_MIGRATE_EGFX", true)
        XCTAssertFalse(model.progressiveAllowed)
        XCTAssertFalse(model.progressiveBinding.wrappedValue)
        XCTAssertTrue(model.bool("ENABLE_PROGRESSIVE"))
        model.setBool("UDP_MIGRATE_EGFX", false)
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
    }

    func testIncompatibleCaptureOptions() {
        let controller = AppController()
        for config in [["ENABLE_H264": "0"], ["MULTI_MONITOR": "1"], ["CAPTURE_NV12": "1"],
                       ["EXTRA_FLAGS": "--udp-migrate-egfx"]] {
            let model = SettingsModel(controller: controller, sample: config)
            XCTAssertFalse(model.progressiveAllowed)
        }
    }

    func testLegacyPreferenceRemainsEditableWithoutRewritingTheFileOnOpen() {
        let controller = AppController()
        let model = SettingsModel(controller: controller, sample: ["DISABLE_PROGRESSIVE": "1"])
        XCTAssertFalse(model.progressiveBinding.wrappedValue)
        XCTAssertFalse(model.isDirty)
        model.progressiveBinding.wrappedValue = true
        XCTAssertEqual(model.draft["DISABLE_PROGRESSIVE"], "0")
        XCTAssertNil(model.draft["ENABLE_PROGRESSIVE"])
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
    }

    func testExplicitEnableTakesPrecedenceAndEditsKeepBothKeysInSync() {
        let controller = AppController()
        let model = SettingsModel(controller: controller, sample: [
            "ENABLE_PROGRESSIVE": "1", "DISABLE_PROGRESSIVE": "1"
        ])
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
        XCTAssertFalse(model.isDirty)
        model.progressiveBinding.wrappedValue = false
        XCTAssertEqual(model.draft["ENABLE_PROGRESSIVE"], "0")
        XCTAssertEqual(model.draft["DISABLE_PROGRESSIVE"], "1")
        model.progressiveBinding.wrappedValue = true
        XCTAssertEqual(model.draft["ENABLE_PROGRESSIVE"], "1")
        XCTAssertEqual(model.draft["DISABLE_PROGRESSIVE"], "0")
    }

    func testPreferenceUsesTheSameBooleanSpellingsAsTheServer() {
        let controller = AppController()
        for value in ["0", "off", "no", "false"] {
            let model = SettingsModel(controller: controller, sample: ["ENABLE_PROGRESSIVE": value])
            XCTAssertFalse(model.progressiveBinding.wrappedValue, value)
        }
        for value in ["maybe", ""] {
            let model = SettingsModel(controller: controller, sample: ["ENABLE_PROGRESSIVE": value])
            XCTAssertTrue(model.progressiveBinding.wrappedValue, value)
            model.setBool("DISABLE_PROGRESSIVE", true)
            XCTAssertFalse(model.progressiveBinding.wrappedValue, value)
        }
        let model = SettingsModel(controller: controller, sample: ["ENABLE_PROGRESSIVE": "Yes"])
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
        model.setBool("ENABLE_H264", false)
        XCTAssertFalse(model.progressiveBinding.wrappedValue)
        model.progressiveBinding.wrappedValue = false
        XCTAssertTrue(model.bool("ENABLE_PROGRESSIVE"))
        model.setBool("ENABLE_H264", true)
        XCTAssertTrue(model.progressiveBinding.wrappedValue)
    }
}
