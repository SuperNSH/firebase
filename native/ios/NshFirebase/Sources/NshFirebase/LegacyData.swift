import FirebaseFirestore
import FirebaseFunctions
import Foundation
import NshFirebaseBridge

@MainActor
enum LegacyData {
    typealias Reply = (_ value: Any?, _ error: String?) -> Void

    static let names = [
        "firebase.firestore.getDoc",
        "firebase.firestore.setDoc",
        "firebase.firestore.addDoc",
        "firebase.firestore.deleteDoc",
        "firebase.firestore.runQuery",
        "firebase.functions.call",
    ]

    static func call(_ name: String, _ args: [String: Any], _ reply: @escaping Reply) {
        do {
            try Bridge.guarded {
                if name == "firebase.functions.call" {
                    function(args, reply)
                } else {
                    firestore(name, args, reply)
                }
            }
        } catch {
            reply(nil, (error as? BridgeError ?? BridgeError("core/host-error", sdk: error)).hostText)
        }
    }

    private static func function(_ args: [String: Any], _ reply: @escaping Reply) {
        guard let name = text(args, "name") else {
            reply(nil, invalid("firebase.functions.call needs a name")); return
        }
        Functions.functions().httpsCallable(name).call(args["data"]) { result, error in
            if let error {
                reply(nil, failure("functions", error))
                return
            }
            reply(["result": result?.data ?? NSNull()], nil)
        }
    }

    private static func firestore(_ name: String, _ args: [String: Any], _ reply: @escaping Reply) {
        let db = Firestore.firestore()
        switch name {
        case "firebase.firestore.getDoc":
            guard let path = text(args, "path") else {
                reply(nil, invalid("firebase.firestore.getDoc needs a path")); return
            }
            db.document(path).getDocument { snapshot, error in
                if let error {
                    reply(nil, failure("firestore", error))
                    return
                }
                reply([
                    "exists": snapshot?.exists ?? false,
                    "data": snapshot?.data() ?? NSNull(),
                ], nil)
            }
        case "firebase.firestore.setDoc":
            guard let path = text(args, "path"),
                let docData = args["data"] as? [String: Any]
            else {
                reply(nil, invalid("firebase.firestore.setDoc needs a path and a data object")); return
            }
            let merge = args["merge"] as? Bool ?? false
            let done: (Error?) -> Void = { error in
                if let error {
                    reply(nil, failure("firestore", error))
                } else {
                    reply([:], nil)
                }
            }
            merge
                ? db.document(path).setData(docData, merge: true, completion: done)
                : db.document(path).setData(docData, completion: done)
        case "firebase.firestore.addDoc":
            guard let collectionPath = text(args, "collectionPath"),
                let docData = args["data"] as? [String: Any]
            else {
                reply(nil, invalid("firebase.firestore.addDoc needs a collectionPath and a data object")); return
            }
            let document = db.collection(collectionPath).document()
            document.setData(docData) { error in
                if let error {
                    reply(nil, failure("firestore", error))
                } else {
                    reply(["id": document.documentID], nil)
                }
            }
        case "firebase.firestore.deleteDoc":
            guard let path = text(args, "path") else {
                reply(nil, invalid("firebase.firestore.deleteDoc needs a path")); return
            }
            db.document(path).delete { error in
                if let error {
                    reply(nil, failure("firestore", error))
                } else {
                    reply([:], nil)
                }
            }
        case "firebase.firestore.runQuery":
            guard let collectionPath = text(args, "collectionPath") else {
                reply(nil, invalid("firebase.firestore.runQuery needs a collectionPath")); return
            }
            var query: Query = db.collection(collectionPath)
            if let cond = args["where"] as? [String: Any] {
                guard let field = cond["field"] as? String, let op = cond["op"] as? String else {
                    reply(nil, invalid("runQuery where needs a field and an op")); return
                }
                let value = cond["value"] ?? NSNull()
                switch op {
                case "==": query = query.whereField(field, isEqualTo: value)
                case "!=": query = query.whereField(field, isNotEqualTo: value)
                case "<": query = query.whereField(field, isLessThan: value)
                case "<=": query = query.whereField(field, isLessThanOrEqualTo: value)
                case ">": query = query.whereField(field, isGreaterThan: value)
                case ">=": query = query.whereField(field, isGreaterThanOrEqualTo: value)
                case "array-contains": query = query.whereField(field, arrayContains: value)
                case "in", "not-in", "array-contains-any":
                    guard let values = value as? [Any] else {
                        reply(nil, invalid("where op \(op) needs an array value")); return
                    }
                    switch op {
                    case "in": query = query.whereField(field, in: values)
                    case "not-in": query = query.whereField(field, notIn: values)
                    default: query = query.whereField(field, arrayContainsAny: values)
                    }
                default:
                    reply(nil, invalid("unknown where op")); return
                }
            }
            if let order = args["orderBy"] as? [String: Any], let field = order["field"] as? String {
                query = order["direction"] as? String == "desc"
                    ? query.order(by: field, descending: true)
                    : query.order(by: field)
            }
            if let limit = args["limit"] as? NSNumber {
                query = query.limit(to: limit.intValue)
            }
            query.getDocuments { snapshot, error in
                if let error {
                    reply(nil, failure("firestore", error))
                    return
                }
                let docs = snapshot?.documents.map { doc in
                    ["id": doc.documentID, "data": doc.data()]
                } ?? []
                reply(["docs": docs], nil)
            }
        default:
            reply(nil, invalid("no handler for \(name)"))
        }
    }

    private static func text(_ args: [String: Any], _ key: String) -> String? {
        args[key] as? String
    }

    private nonisolated static func invalid(_ message: String) -> String {
        BridgeError("core/invalid-argument", message).hostText
    }

    private nonisolated static let codes = [
        "ok", "cancelled", "unknown", "invalid-argument", "deadline-exceeded", "not-found",
        "already-exists", "permission-denied", "resource-exhausted", "failed-precondition", "aborted",
        "out-of-range", "unimplemented", "internal", "unavailable", "data-loss", "unauthenticated",
    ]

    private nonisolated static func failure(_ product: String, _ error: Error) -> String {
        let code = (error as NSError).code
        let name = codes.indices.contains(code) ? codes[code] : "unknown"
        return BridgeError("\(product)/\(name)", sdk: error).hostText
    }
}

extension BridgeError {
    var hostText: String { "nshfb2:" + json }
}
