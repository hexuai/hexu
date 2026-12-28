import XCTest

final class Smoke: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
    }

    func testNativeConnectionFormHandsOffToTPUI() {
        app.launchArguments = ["-endpoint", "ws://127.0.0.1:17677/ws"]
        app.launch()
        let connect = app.buttons["Connect"]
        XCTAssertTrue(connect.waitForExistence(timeout: 12))
        connect.tap()
        XCTAssertTrue(app.navigationBars["Connect to Paseo"].waitForNonExistence(timeout: 5))
    }

    func testInvalidPairingLinkStaysInTheForm() {
        app.launchArguments = ["-endpoint", "https://app.paseo.sh/#offer=invalid"]
        app.launch()
        let connect = app.buttons["Connect"]
        XCTAssertTrue(connect.waitForExistence(timeout: 12))
        connect.tap()
        XCTAssertTrue(app.staticTexts["Enter a WebSocket URL or a valid Paseo pairing link"].waitForExistence(timeout: 5))
    }
}
