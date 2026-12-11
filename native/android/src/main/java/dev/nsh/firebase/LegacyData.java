package dev.nsh.firebase;

import com.google.firebase.firestore.DocumentSnapshot;
import com.google.firebase.firestore.FirebaseFirestore;
import com.google.firebase.firestore.Query;
import com.google.firebase.firestore.SetOptions;
import com.google.firebase.functions.FirebaseFunctions;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

final class LegacyData {
    static final String[] NAMES = {
            "firebase.firestore.getDoc", "firebase.firestore.setDoc",
            "firebase.firestore.addDoc", "firebase.firestore.deleteDoc",
            "firebase.firestore.runQuery", "firebase.functions.call",
    };

    private LegacyData() {}

    static void run(String name, Map<?, ?> args, NshFirebase.Reply reply) {
        switch (name) {
            case "firebase.firestore.getDoc": firestoreGetDoc(args, reply); break;
            case "firebase.firestore.setDoc": firestoreSetDoc(args, reply); break;
            case "firebase.firestore.addDoc": firestoreAddDoc(args, reply); break;
            case "firebase.firestore.deleteDoc": firestoreDeleteDoc(args, reply); break;
            case "firebase.firestore.runQuery": firestoreRunQuery(args, reply); break;
            case "firebase.functions.call": functionsCall(args, reply); break;
            default: reply.reject("firebase/unimplemented: " + name);
        }
    }

    private static void firestoreGetDoc(Map<?, ?> args, NshFirebase.Reply reply) {
        String path = str(args, "path");
        if (path.isEmpty()) {
            reply.reject("firebase/firestore: getDoc needs a path");
            return;
        }
        FirebaseFirestore.getInstance().document(path).get()
                .addOnSuccessListener(doc -> {
                    Map<String, Object> out = new HashMap<>();
                    out.put("exists", doc.exists());
                    out.put("data", doc.getData());
                    reply.resolve(out);
                })
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: getDoc " + path + " failed: " + e.getMessage()));
    }

    private static void firestoreSetDoc(Map<?, ?> args, NshFirebase.Reply reply) {
        String path = str(args, "path");
        Object data = args == null ? null : args.get("data");
        if (path.isEmpty() || !(data instanceof Map)) {
            reply.reject("firebase/firestore: setDoc needs a path and a data object");
            return;
        }
        @SuppressWarnings("unchecked")
        com.google.android.gms.tasks.Task<Void> task = bool(args, "merge")
                ? FirebaseFirestore.getInstance().document(path).set((Map<String, Object>) data, SetOptions.merge())
                : FirebaseFirestore.getInstance().document(path).set((Map<String, Object>) data);
        task.addOnSuccessListener(v -> reply.resolve(Boolean.TRUE))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: setDoc " + path + " failed: " + e.getMessage()));
    }

    private static void firestoreAddDoc(Map<?, ?> args, NshFirebase.Reply reply) {
        String collectionPath = str(args, "collectionPath");
        Object data = args == null ? null : args.get("data");
        if (collectionPath.isEmpty() || !(data instanceof Map)) {
            reply.reject("firebase/firestore: addDoc needs a collectionPath and a data object");
            return;
        }
        @SuppressWarnings("unchecked")
        com.google.android.gms.tasks.Task<com.google.firebase.firestore.DocumentReference> task =
                FirebaseFirestore.getInstance().collection(collectionPath).add((Map<String, Object>) data);
        task.addOnSuccessListener(ref -> reply.resolve(map("id", ref.getId())))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: addDoc " + collectionPath + " failed: " + e.getMessage()));
    }

    private static void firestoreDeleteDoc(Map<?, ?> args, NshFirebase.Reply reply) {
        String path = str(args, "path");
        if (path.isEmpty()) {
            reply.reject("firebase/firestore: deleteDoc needs a path");
            return;
        }
        FirebaseFirestore.getInstance().document(path).delete()
                .addOnSuccessListener(v -> reply.resolve(Boolean.TRUE))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: deleteDoc " + path + " failed: " + e.getMessage()));
    }

    private static void firestoreRunQuery(Map<?, ?> args, NshFirebase.Reply reply) {
        String collectionPath = str(args, "collectionPath");
        if (collectionPath.isEmpty()) {
            reply.reject("firebase/firestore: runQuery needs a collectionPath");
            return;
        }
        Query query = FirebaseFirestore.getInstance().collection(collectionPath);
        Map<?, ?> cond = mapArg(args, "where");
        if (cond != null) {
            String field = str(cond, "field");
            String op = str(cond, "op");
            Object value = cond.get("value");
            switch (op) {
                case "==": query = query.whereEqualTo(field, value); break;
                case "!=": query = query.whereNotEqualTo(field, value); break;
                case "<": query = query.whereLessThan(field, value); break;
                case "<=": query = query.whereLessThanOrEqualTo(field, value); break;
                case ">": query = query.whereGreaterThan(field, value); break;
                case ">=": query = query.whereGreaterThanOrEqualTo(field, value); break;
                case "array-contains": query = query.whereArrayContains(field, value); break;
                case "in": query = query.whereIn(field, objectList(value)); break;
                case "not-in": query = query.whereNotIn(field, objectList(value)); break;
                case "array-contains-any": query = query.whereArrayContainsAny(field, objectList(value)); break;
                default:
                    reply.reject("firebase/firestore: unknown where op " + op);
                    return;
            }
        }
        Map<?, ?> order = mapArg(args, "orderBy");
        if (order != null && !str(order, "field").isEmpty()) {
            query = query.orderBy(str(order, "field"),
                    "desc".equals(str(order, "direction"))
                            ? Query.Direction.DESCENDING : Query.Direction.ASCENDING);
        }
        Number limit = (Number) (args == null ? null : args.get("limit"));
        if (limit != null) query = query.limit(limit.intValue());
        query.get()
                .addOnSuccessListener(snapshot -> {
                    List<Map<String, Object>> docs = new ArrayList<>();
                    for (DocumentSnapshot doc : snapshot.getDocuments()) {
                        Map<String, Object> entry = new HashMap<>();
                        entry.put("id", doc.getId());
                        entry.put("data", doc.getData());
                        docs.add(entry);
                    }
                    reply.resolve(map("docs", docs));
                })
                .addOnFailureListener(e -> reply.reject(
                        "firebase/firestore: runQuery " + collectionPath + " failed: " + e.getMessage()));
    }

    private static void functionsCall(Map<?, ?> args, NshFirebase.Reply reply) {
        String name = str(args, "name");
        if (name.isEmpty()) {
            reply.reject("firebase/functions: call needs a name");
            return;
        }
        FirebaseFunctions.getInstance().getHttpsCallable(name)
                .call(args == null ? null : args.get("data"))
                .addOnSuccessListener(result -> reply.resolve(map("result", result.getData())))
                .addOnFailureListener(e -> reply.reject(
                        "firebase/functions: call " + name + " failed: " + e.getMessage()));
    }

    private static Map<?, ?> mapArg(Map<?, ?> args, String key) {
        Object value = args == null ? null : args.get(key);
        return value instanceof Map ? (Map<?, ?>) value : null;
    }

    @SuppressWarnings("unchecked")
    private static List<Object> objectList(Object value) {
        return value instanceof List ? (List<Object>) value : new ArrayList<>();
    }

    private static String str(Map<?, ?> args, String key) { return str(args, key, ""); }

    private static String str(Map<?, ?> args, String key, String fallback) {
        Object value = args == null ? null : args.get(key);
        return value instanceof String ? (String) value : fallback;
    }

    private static boolean bool(Map<?, ?> args, String key) {
        Object value = args == null ? null : args.get(key);
        return value instanceof Boolean ? (Boolean) value : false;
    }

    private static Map<String, Object> map(String key, Object value) {
        Map<String, Object> out = new HashMap<>();
        out.put(key, value);
        return out;
    }
}
