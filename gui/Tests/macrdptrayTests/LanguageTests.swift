import XCTest
@testable import macrdptray

final class LanguageTests: XCTestCase {
    func testImpliedGatherKeepsTheOptionalPreference() {
        let settings = SettingsModel(controller: AppController(), sample: ["VIRTUAL_DISPLAY": "1"])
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
        let settings = SettingsModel(controller: AppController(), sample: ["VIRTUAL_DISPLAY": "1", "PRIMARY_MODE": "none"])
        settings.setPrimaryMode("detach")
        XCTAssertTrue(settings.bool("LOCK_ON_DISCONNECT"))
        settings.setBool("LOCK_ON_DISCONNECT", false)
        settings.setBool("AUTO_UNLOCK", true)
        settings.setResolution("1280x720")
        XCTAssertFalse(settings.bool("LOCK_ON_DISCONNECT"))
        XCTAssertTrue(settings.bool("AUTO_UNLOCK"))
    }

    func testSystemLanguageHonorsPreferredOrderScriptAndRegion() {
        for (tags, choice): ([String], Language) in [
            (["fr-FR", "zh_HK", "en"], .traditional), (["zh-TW"], .traditional),
            (["zh-Hans-TW"], .simplified), (["zh-Hant-CN"], .traditional),
            (["zh-SG"], .simplified), (["ja-JP"], .japanese), (["en-GB", "ja"], .english),
            (["fr", "de"], .english), ([], .english)
        ] {
            XCTAssertEqual(Language.system.resolved(preferred: tags), choice)
            XCTAssertEqual(Language.japanese.resolved(preferred: tags), .japanese)
        }
    }

    func testChoiceSurvivesRelaunchAndDoesNotChangeSettingsDraft() throws {
        let suite = "macrdp.test.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set("unknown", forKey: AppLanguage.key)
        let language = AppLanguage(defaults: defaults)
        XCTAssertEqual(language.choice, .system)
        let controller = AppController()
        let settings = SettingsModel(controller: controller, sample: ["VIRTUAL_DISPLAY": "1"])
        settings.section = .display
        settings.setResolution("1280x720")
        let draft = settings.draft
        for option in Language.allCases.reversed() {
            language.select(option)
            XCTAssertEqual(AppLanguage(defaults: defaults).choice, option)
            XCTAssertEqual(settings.draft, draft)
            XCTAssertEqual(settings.section, .display)
            XCTAssertTrue(settings.isDirty)
        }
    }

    func testAllTranslationsPreservePlaceholders() {
        let entries = AppLanguage.entries
        XCTAssertEqual(entries.count, CommonStrings.entries.count + SettingsStrings.entries.count + TrayStrings.entries.count)
        for (key, translation) in entries {
            for option in Language.allCases where option != .system {
                let actual = translation.value(for: option, key: key)
                XCTAssertFalse(actual.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, key)
                XCTAssertEqual(actual.components(separatedBy: "%@").count, key.components(separatedBy: "%@").count, key)
            }
        }
        XCTAssertEqual(AppLanguage.text("%@ of 3 complete", in: .simplified, arguments: ["2"]), "已完成 2 / 3")
        XCTAssertEqual(AppLanguage.text("%@ of 3 complete", in: .japanese, arguments: ["2"]), "3 項目中 2 項目完了")
        XCTAssertEqual(AppLanguage.text("Unknown %@ %@", in: .traditional, arguments: ["%@ ", "50%"]), "Unknown %@  50%")
    }

    func testVisibleSectionsAndGuideRespondToSwitchingInPlace() {
        let language = AppLanguage.shared
        let previous = language.choice
        defer { language.preview(previous) }
        for (option, title, action): (Language, String, String) in [
            (.simplified, "显示", "开始使用…"), (.traditional, "顯示器", "開始使用…"),
            (.japanese, "ディスプレイ", "設定ガイド…"), (.english, "Display", "Setup Guide…")
        ] {
            language.preview(option)
            XCTAssertEqual(SettingsSection.display.title, title)
            XCTAssertEqual(SetupText.guide, action)
        }
    }
}
