import XCTest
@testable import macrdptray

final class SetupGuideTests: XCTestCase {
    func testStartDoesNotKillAnAgentLaunchedByBootstrap() {
        for (running, reloaded) in [(false, false), (false, true), (true, true)] {
            XCTAssertEqual(FirstLaunch.startArguments(service: "svc", running: running, reloaded: reloaded),
                           ["kickstart", "svc"])
        }
        XCTAssertEqual(FirstLaunch.startArguments(service: "svc", running: true, reloaded: false),
                       ["kickstart", "-k", "svc"])
    }

    func testOnlyANewInstallShowsTheGuideAutomatically() {
        XCTAssertTrue(FirstLaunch.shouldShow(alreadyShown: false, agentInstalled: false))
        XCTAssertFalse(FirstLaunch.shouldShow(alreadyShown: true, agentInstalled: false))
        XCTAssertFalse(FirstLaunch.shouldShow(alreadyShown: false, agentInstalled: true))
        XCTAssertFalse(FirstLaunch.shouldShow(alreadyShown: true, agentInstalled: true))
    }

    func testOnlyMissingPermissionsOnTheCurrentServerCanBeRequested() {
        let app = AppController()
        let model = SetupModel(controller: app)
        XCTAssertFalse(model.canRequest(.check))
        model.pid = 51
        model.snapshot = PermissionSnapshot(pid: 51, screen: true, accessibility: false,
                                            checkedAt: 123, requestID: "", restartNeeded: false)
        XCTAssertTrue(model.canRequest(.check))
        XCTAssertFalse(model.canRequest(.screen))
        XCTAssertTrue(model.canRequest(.accessibility))
        XCTAssertFalse(model.granted)
        model.authBlocked = true
        XCTAssertFalse(model.canRequest(.accessibility))
        model.authBlocked = false
        model.pid = 52
        XCTAssertFalse(model.canRequest(.accessibility))
        model.snapshot = PermissionSnapshot(pid: 52, screen: true, accessibility: true,
                                            checkedAt: 456, requestID: "", restartNeeded: true)
        XCTAssertTrue(model.granted)
        XCTAssertTrue(model.needsRestart)
        XCTAssertFalse(model.canRequest(.accessibility))
        XCTAssertTrue(model.canRequest(.check))
    }
}
