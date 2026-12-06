import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

final class ProductionNamesTests: XCTestCase {
    func testProductionWordsMatch() {
        for name in ["orders-prod", "prod", "PRD", "production", "live", "prod1.db.internal", "api@live", "eu_prd02", "arn:aws:eks:x:1:cluster/acme-prod"] {
            XCTAssertTrue(ProductionNames.matches(name), name)
        }
    }

    func testOtherWordsDont() {
        for name in ["", "orders-local", "product-api", "delivery", "reproduce", "prodigy", "liveness", "localhost"] {
            XCTAssertFalse(ProductionNames.matches(name), name)
        }
    }

    func testSignalSaysWhichName() {
        XCTAssertEqual(ProductionNames.signal([("name", "orders"), ("host", " db.prod.internal ")]), "host db.prod.internal")
        XCTAssertNil(ProductionNames.signal([("name", "orders"), ("host", "localhost")]))
    }

    /// Terraform's default is the shared rule, so the two never drift apart.
    func testTerraformDefaultIsTheSharedRule() {
        XCTAssertEqual(TerraformClassifier.defaultPattern, ProductionNames.pattern)
    }
}
