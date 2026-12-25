import Foundation
import OvertermModelKit

// `overterm-model`, in Overterm.app/Contents/Helpers (Scripts/make-app.sh):
// reads one 3D file for the editor's preview and writes its triangles to
// stdout (`ModelWire`), then exits. A process of its own, because a model
// comes from anywhere: a reader that crashes, hangs or eats memory takes a
// preview with it, never the terminals; what it held is gone when it exits;
// and the kernel, not our word, keeps it to the file's own folder, with no
// network and nothing to write (`Sandbox`).
//
//     overterm-model <format> <file> [<folder of the CAD reader's files>]
//
// Exit 0 with the model; 2 with a sentence for the preview instead.

ModelTool.run(Array(CommandLine.arguments.dropFirst()))
