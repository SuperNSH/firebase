package dev.nsh.firebase;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.TreeSet;

public class ContractTest {
    private static final Path CONTRACT = Paths.get(System.getProperty("nsh.contract"));

    private static String readUtf8(Path path) throws Exception {
        return new String(Files.readAllBytes(path), StandardCharsets.UTF_8);
    }

    private static List<JSONObject> objects(JSONArray array) throws Exception {
        List<JSONObject> list = new ArrayList<>();
        for (int i = 0; i < array.length(); i++) list.add(array.getJSONObject(i));
        return list;
    }

    private static List<String> fields(JSONObject object) {
        List<String> names = new ArrayList<>();
        for (Iterator<String> keys = object.keys(); keys.hasNext(); ) names.add(keys.next());
        return names;
    }

    private static List<JSONObject> androidCalls() throws Exception {
        List<JSONObject> calls = new ArrayList<>();
        JSONObject wire = new JSONObject(readUtf8(CONTRACT.resolve("wire.json")));
        for (JSONObject call : objects(wire.getJSONArray("calls"))) {
            if (call.optBoolean("hostOnly")) continue;
            if (call.getJSONArray("platforms").toString().contains("\"android\"")) calls.add(call);
        }
        return calls;
    }

    private static JSONObject vector(String name) throws Exception {
        String[] parts = name.split("\\.");
        return new JSONObject(readUtf8(
                CONTRACT.resolve("vectors").resolve(parts[1]).resolve(parts[2] + ".json")));
    }

    private static String pascal(String name) {
        StringBuilder pascal = new StringBuilder();
        for (String part : name.substring("firebase.".length()).split("[.-]")) {
            pascal.append(Character.toUpperCase(part.charAt(0))).append(part.substring(1));
        }
        return pascal.toString();
    }

    private static Object comparable(Object value) {
        if (value == null || value == JSONObject.NULL) return "null";
        if (value instanceof Number) return ((Number) value).doubleValue();
        if (value instanceof JSONObject) {
            Map<String, Object> map = new TreeMap<>();
            for (String key : fields((JSONObject) value)) map.put(key, comparable(((JSONObject) value).opt(key)));
            return map;
        }
        if (value instanceof JSONArray) {
            List<Object> list = new ArrayList<>();
            for (int i = 0; i < ((JSONArray) value).length(); i++) list.add(comparable(((JSONArray) value).opt(i)));
            return list;
        }
        return value;
    }

    @Test
    public void theHandlersAreExactlyTheContractsAndroidCalls() throws Exception {
        TreeSet<String> names = new TreeSet<>();
        for (JSONObject call : androidCalls()) names.add(call.getString("name"));
        assertTrue(names.size() > 90);
        assertEquals(names, new TreeSet<>(NshFirebaseHandlers.names()));
        assertEquals(names, new TreeSet<>(Arrays.asList(Wire.CALLS)));
    }

    @Test
    public void everyArgumentVectorDecodes() throws Exception {
        for (JSONObject call : androidCalls()) {
            String name = call.getString("name");
            JSONObject shape = call.getJSONObject("args");
            if (shape.length() == 0) continue;
            Class<?> type = Class.forName("dev.nsh.firebase.Wire$" + pascal(name) + "Args");
            List<JSONObject> examples = objects(vector(name).getJSONArray("args"));
            assertFalse(name, examples.isEmpty());
            for (JSONObject example : examples) {
                Object decoded = type.getConstructor(JSONObject.class).newInstance(example);
                for (String field : fields(shape)) {
                    assertEquals(name + " " + field, comparable(example.opt(field)),
                            comparable(type.getField(field).get(decoded)));
                }
            }
        }
    }

    @Test
    public void everyReplyVectorIsWhatTheBridgeBuilds() throws Exception {
        Map<String, Method> builders = new HashMap<>();
        for (Method method : Wire.class.getMethods()) builders.put(method.getName(), method);
        String wire = readUtf8(CONTRACT.resolve("wire.json"));
        for (JSONObject call : androidCalls()) {
            JSONObject shape = call.optJSONObject("reply");
            if (shape == null || shape.length() == 0) continue;
            String name = call.getString("name");
            String camel = pascal(name);
            Method builder = builders.get(Character.toLowerCase(camel.charAt(0)) + camel.substring(1) + "Reply");
            assertNotNull(name, builder);
            int reply = wire.indexOf("\"reply\":", wire.indexOf("\"name\":\"" + name + "\""));
            List<String> fields = fields(shape);
            fields.sort(Comparator.comparingInt(field -> wire.indexOf("\"" + field + "\":", reply)));
            for (JSONObject expected : objects(vector(name).getJSONArray("replies"))) {
                Object[] values = new Object[fields.size()];
                for (int i = 0; i < values.length; i++) {
                    values[i] = value(expected.opt(fields.get(i)), builder.getParameterTypes()[i]);
                }
                assertEquals(name, comparable(expected), comparable(builder.invoke(null, values)));
            }
        }
    }

    private static Object value(Object value, Class<?> type) {
        if (value == null || value == JSONObject.NULL) return null;
        if (type == long.class || type == Long.class) return ((Number) value).longValue();
        if (type == double.class || type == Double.class) return ((Number) value).doubleValue();
        return value;
    }

    @Test
    public void everyCallWithoutItsSdkIsAnsweredOnceAsUnavailable() {
        for (String name : Wire.CALLS) {
            List<String> codes = new ArrayList<>();
            NshFirebaseHandlers.run(null, name, new JSONObject(), new NshFirebaseReply((ok, value) ->
                    codes.add(ok ? "resolved" : value.optString("code"))));
            assertEquals(name, List.of("core/unavailable"), codes);
        }
    }

    @Test
    public void aReplyIsCompletedOnce() {
        List<String> answers = new ArrayList<>();
        NshFirebaseReply reply = new NshFirebaseReply((ok, value) -> answers.add(ok + " " + value));
        reply.resolve();
        reply.resolve();
        reply.fail("core/host-error", "too late");
        assertEquals(List.of("true {}"), answers);
    }

    @Test
    public void aFailureNamesTheErrorAndNotItsText() {
        List<JSONObject> answers = new ArrayList<>();
        NshFirebaseReply reply = new NshFirebaseReply((ok, value) -> answers.add(value));
        reply.fail("messaging/token-failed", new IllegalStateException("token abc123 was refused"));
        assertEquals("messaging/token-failed", answers.get(0).optString("code"));
        assertEquals("IllegalStateException", answers.get(0).optJSONObject("details").optString("nativeCode"));
        assertFalse(answers.get(0).toString().contains("abc123"));
    }

    @Test
    public void eventsWaitUntilSomethingListens() {
        List<String> sent = new ArrayList<>();
        NshFirebaseEvents.setSink((name, payload) -> false);
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_TOKEN_REFRESHED, new JSONObject());
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_DELETED_MESSAGES, new JSONObject());
        NshFirebaseEvents.emit(Wire.EVENT_MESSAGING_TOKEN_REFRESHED, new JSONObject());
        NshFirebaseEvents.setSink((name, payload) -> sent.add(name));
        assertEquals(List.of(Wire.EVENT_MESSAGING_DELETED_MESSAGES, Wire.EVENT_MESSAGING_TOKEN_REFRESHED), sent);
    }
}
