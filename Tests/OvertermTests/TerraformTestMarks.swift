import Foundation

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

/// A person's own production marks for Terraform's fixtures: no root is
/// production by its names until `terraform.productionPattern` says which.
enum TerraformTestMarks {
    /// What someone would write to have prod, prd, production and live count.
    static let pattern = #"(^|[-_/.:@])(prod|prd|production|live)\d*([-_/.:@]|$)"#
    static let settings = TerraformClassSettings(pattern: pattern)
}
