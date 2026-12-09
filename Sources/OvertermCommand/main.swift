import Foundation
import OvertermCLIKit

// `overterm`, in Overterm.app/Contents/Helpers (Scripts/make-app.sh), on
// the PATH of Overterm's own panes only (`OvertermCLIPath`).
let outcome = await OvertermCLI.run(Array(CommandLine.arguments.dropFirst()), environment: ProcessInfo.processInfo.environment)
if !outcome.out.isEmpty { FileHandle.standardOutput.write(Data(outcome.out.utf8)) }
if !outcome.err.isEmpty { FileHandle.standardError.write(Data(outcome.err.utf8)) }
exit(outcome.code)
