import XCTest

@testable import Overterm

/// The two postures: ordinary settings, matched back or Custom.
final class BrowserPresetsTests: XCTestCase {
    func testEveryKeyAPresetWritesIsASettingAndItsValueFits() throws {
        for preset in BrowserPreset.allCases {
            for (key, value) in preset.values {
                let spec = try XCTUnwrap(SettingsSchema.byKey[key], key)
                XCTAssertNil(spec.problem(with: value), "\(preset): \(key) = \(value)")
            }
        }
    }

    func testTheSettingsMatchAPresetOrCustom() {
        for preset in BrowserPreset.allCases {
            XCTAssertEqual(BrowserPreset.matching { preset.values[$0] }, preset)
        }
        var mixed = BrowserPreset.main.values
        mixed["browser.shields"] = .bool(false)
        XCTAssertNil(BrowserPreset.matching { mixed[$0] }, "one changed: Custom")
        var spelled = BrowserPreset.main.values
        spelled["browser.suspendAfter"] = .double(30)
        XCTAssertEqual(BrowserPreset.matching { spelled[$0] }, .main, "30.0 is 30")
    }

    func testThePresetsDiffer() {
        XCTAssertNotEqual(BrowserPreset.main.values, BrowserPreset.dev.values)
        XCTAssertEqual(BrowserPreset.main.values["browser.opensIn"], .string("page"))
        XCTAssertEqual(BrowserPreset.dev.values["browser.opensIn"], .string("column"))
    }
}
