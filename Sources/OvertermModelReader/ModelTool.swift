import Foundation
import OvertermModelKit

enum ModelTool {
    /// How much of the Mac's memory it may take: OpenCASCADE needs a hundred
    /// times a STEP file's size.
    static let memory: UInt64 = 4 << 30

    static func run(_ arguments: [String]) -> Never {
        do {
            guard arguments.count >= 2, let format = ModelFormat(rawValue: arguments[0]) else { throw ModelError("overterm-model <format> <file> [<resources>]") }
            limitItself()
            let model = try read(format, arguments[1], resources: arguments.count > 2 ? arguments[2] : nil)
            write(try ModelWire.encode(model))
            exit(0)
        } catch {
            say((error as? ModelError)?.sentence ?? "This file can't be read.")
        }
    }

    private static func read(_ format: ModelFormat, _ path: String, resources: String?) throws -> Model3D {
        let limits = ModelLimits.standard
        guard let real = SiblingFiles.real(path) else { throw ModelError("The file can't be read.") }
        let descriptor = open(real, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard descriptor >= 0 else { throw ModelError("The file can't be read.") }
        var info = stat()
        guard fstat(descriptor, &info) == 0, info.st_mode & S_IFMT == S_IFREG else { throw ModelError("Not a regular file.") }
        let most = format.isCAD ? limits.cadBytes : limits.fileBytes
        guard info.st_size <= most else {
            throw ModelError("Too large to show here: this \(format.name) file is \(ModelLimits.size(info.st_size)), and \(ModelLimits.size(most)) is the most that is read.")
        }
        // All of it now: a script writing it again meanwhile changes nothing.
        let data = try FileHandle(fileDescriptor: descriptor, closeOnDealloc: true).readToEnd() ?? Data()
        guard !data.isEmpty else { throw ModelError("This file is empty.") }
        if format.isCAD {
            guard data.withUnsafeBytes({ CADFacts.looksRight($0, format) }) else { throw ModelError("This isn't \(format == .iges ? "an" : "a") \(format.name) file: it doesn't begin as one.") }
            guard let resources, let engine = CADEngine(folder: resources) else { throw ModelError("This build of Overterm has no CAD reader, so \(format.name) files can't be shown.") }
            try Sandbox.enter(readable: nil)
            return try engine.read(data, format, limits)
        }
        let folder = (real as NSString).deletingLastPathComponent
        try Sandbox.enter(readable: format.hasSiblings ? folder : nil, usd: format == .usd)
        if format == .usd { return try USDReader.read(URL(fileURLWithPath: real), limits) }
        return try ModelReader.read(data, format: format, siblings: SiblingFiles(of: URL(fileURLWithPath: real)), limits: limits, picture: Pictures.decode)
    }

    static func say(_ sentence: String) -> Never {
        write(Data(sentence.utf8))
        exit(2)
    }

    private static func write(_ data: Data) {
        data.withUnsafeBytes { bytes in
            var offset = 0
            while offset < bytes.count {
                let wrote = Darwin.write(1, bytes.baseAddress! + offset, min(bytes.count - offset, 1 << 20))
                if wrote < 0 {
                    if errno == EINTR { continue }
                    _exit(1)
                }
                offset += wrote
            }
        }
    }

    /// Ends itself past its memory or its time: the app would, but a parser
    /// caught in a file made to grow does so faster than anybody looks.
    private static func limitItself() {
        var cpu = rlimit(rlim_cur: 300, rlim_max: 300)
        setrlimit(RLIMIT_CPU, &cpu)
        var core = rlimit(rlim_cur: 0, rlim_max: 0)
        setrlimit(RLIMIT_CORE, &core)
        let watch = Thread {
            while true {
                usleep(50_000)
                if footprint() > memory {
                    let sentence = "This file needs more than \(ModelLimits.size(Int64(memory))) of memory to show, so it wasn't."
                    _ = sentence.withCString { Darwin.write(1, $0, strlen($0)) }
                    _exit(2)
                }
            }
        }
        watch.qualityOfService = .userInitiated
        watch.start()
    }

    private static func footprint() -> UInt64 {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
        }
        return result == KERN_SUCCESS ? info.phys_footprint : 0
    }
}
