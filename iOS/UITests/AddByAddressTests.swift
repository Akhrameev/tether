import XCTest

/// Add a Mac by Address: a typed address leads to the code sheet for that address. Needs no Mac:
/// it stops before pairing.
final class AddByAddressTests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    @MainActor
    func testATypedAddressOpensTheCodeSheet() throws {
        let app = XCUIApplication()
        app.launchArguments = ["-TetherResetPairings"]
        app.launch()

        let add = app.buttons["addByAddress"]
        XCTAssertTrue(add.waitForExistence(timeout: 10), "no Add a Mac by Address button")
        add.tap()
        let field = app.textFields["macAddress"]
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        let next = app.buttons.matching(identifier: "addressNext").firstMatch
        XCTAssertFalse(next.isEnabled, "Next works before an address is typed")

        // Not an address: refused with a reason.
        field.typeText("not an address")
        XCTAssertTrue(app.descendants(matching: .any)["addressError"].waitForExistence(timeout: 5))
        XCTAssertFalse(next.isEnabled)

        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 14) + "test-mac.example-tailnet.ts.net")
        XCTAssertTrue(next.isEnabled)
        next.tap()

        XCTAssertTrue(app.textFields["pairingCode"].waitForExistence(timeout: 10), "the code sheet did not open")
        XCTAssertTrue(app.navigationBars["Pair with Mac"].exists)
        app.buttons["Cancel"].tap()
    }
}
