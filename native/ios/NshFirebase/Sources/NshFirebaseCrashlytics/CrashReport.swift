import FirebaseCrashlytics
import Foundation
import NshFirebaseBridge

struct CrashReport {
    let name: String
    let reason: String
    let code: Int
    let frames: [WireStackFrame]
    let fatal: Bool
    let information: [String]

    init(_ args: CrashlyticsRecordErrorArgs) {
        name = args.name ?? "dev.nsh.firebase.crashlytics"
        reason = args.reason.map { "\(args.message). Error thrown \($0)." } ?? args.message
        switch args.code {
        case .int(let number): code = Int(number)
        case .string(let word): code = Int(word) ?? 0
        default: code = 0
        }
        frames = args.frames ?? Self.frames(inStack: args.stack ?? "")
        fatal = args.fatal ?? false
        information = args.information ?? []
    }

    var error: NSError {
        NSError(domain: name, code: code, userInfo: [NSLocalizedDescriptionKey: reason])
    }

    var model: ExceptionModel {
        let model = ExceptionModel(name: name, reason: reason)
        model.stackTrace = frames.map {
            StackFrame(symbol: $0.method, file: $0.file, line: Int($0.line))
        }
        return model
    }

    static func frames(inStack stack: String) -> [WireStackFrame] {
        stack.split(separator: "\n").compactMap { frame(String($0)) }
    }

    private static let patterns = [
        #"^\s*at (.+?) \((.+?):(\d+)(?::(\d+))?\)\s*$"#,
        #"^\s*at ()(.+?):(\d+)(?::(\d+))?\s*$"#,
        #"^\s*(.*?)@(.+?):(\d+)(?::(\d+))?\s*$"#,
    ].map { try! NSRegularExpression(pattern: $0) }

    private static func frame(_ line: String) -> WireStackFrame? {
        let text = line as NSString
        for pattern in patterns {
            guard
                let match = pattern.firstMatch(
                    in: line, range: NSRange(location: 0, length: text.length)),
                let number = Int64(text.substring(with: match.range(at: 3)))
            else { continue }
            let method = text.substring(with: match.range(at: 1))
            let column = match.range(at: 4)
            return WireStackFrame(
                file: text.substring(with: match.range(at: 2)), line: number,
                column: column.location == NSNotFound ? nil : Int64(text.substring(with: column)),
                method: method.isEmpty ? "<anonymous>" : method)
        }
        return nil
    }
}
