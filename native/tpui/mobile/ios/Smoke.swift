import XCTest

final class Smoke: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launchArguments = ["-endpoint", "ws://127.0.0.1:17677/ws"]
        app.launch()
    }

    private var agent: XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Mobile test'")).firstMatch
    }

    private func tap(_ element: XCUIElement) {
        XCTAssertTrue(element.waitForExistence(timeout: 6))
        element.tap()
    }

    func testConversation() {
        tap(app.textFields.firstMatch)
        tap(app.buttons["Connect"])
        tap(agent)
        XCTAssertTrue(app.staticTexts["Ready for a message."].waitForExistence(timeout: 5))
        let field = app.textFields.firstMatch
        let send = app.buttons["Send"]
        XCTAssertFalse(send.isEnabled)
        tap(field)
        field.typeText("reject")
        tap(send)
        XCTAssertTrue(app.staticTexts["Message rejected"].waitForExistence(timeout: 5))
        XCTAssertEqual(field.value as? String, "reject")
        tap(field)
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 6) + "Hello")
        tap(send)
        XCTAssertTrue(app.staticTexts["Hello"].waitForExistence(timeout: 5))
        tap(app.navigationBars.buttons.firstMatch)
        tap(app.buttons["Disconnect"])
        XCTAssertTrue(app.buttons["Connect"].waitForExistence(timeout: 5))
    }

    func testSearchAndDraft() {
        tap(app.buttons["Connect"])
        XCTAssertTrue(agent.waitForExistence(timeout: 6))
        let search = app.searchFields.firstMatch
        tap(search)
        search.typeText("absent")
        XCTAssertTrue(agent.waitForNonExistence(timeout: 3))
        tap(search.buttons.firstMatch)
        search.typeText("tpui")
        tap(agent)
        let field = app.textFields.firstMatch
        tap(field)
        field.typeText("draft")
        tap(app.navigationBars.buttons.firstMatch)
        tap(agent)
        XCTAssertEqual(app.textFields.firstMatch.value as? String, "draft")
    }

    func testCancel() {
        let password = app.secureTextFields.firstMatch
        tap(password)
        password.typeText("wait")
        tap(app.buttons["Connect"])
        tap(app.buttons["Cancel"])
        XCTAssertTrue(app.buttons["Connect"].waitForExistence(timeout: 3))
    }

    func testBadPassword() {
        let password = app.secureTextFields.firstMatch
        tap(password)
        password.typeText("bad")
        tap(app.buttons["Connect"])
        XCTAssertTrue(app.staticTexts["Invalid password"].waitForExistence(timeout: 5))
    }
}
