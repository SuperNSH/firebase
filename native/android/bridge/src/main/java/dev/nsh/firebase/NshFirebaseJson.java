package dev.nsh.firebase;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

public final class NshFirebaseJson {
    private NshFirebaseJson() {}

    public static Map<String, Object> toMap(JSONObject object) {
        Map<String, Object> map = new HashMap<>();
        for (Iterator<String> keys = object.keys(); keys.hasNext(); ) {
            String key = keys.next();
            map.put(key, plain(object.opt(key)));
        }
        return map;
    }

    private static Object plain(Object value) {
        if (value == JSONObject.NULL) return null;
        if (value instanceof JSONObject) return toMap((JSONObject) value);
        if (value instanceof JSONArray) {
            JSONArray array = (JSONArray) value;
            List<Object> list = new ArrayList<>();
            for (int i = 0; i < array.length(); i++) list.add(plain(array.opt(i)));
            return list;
        }
        return value;
    }

    public static Object wholeNumber(Object value) {
        if (value instanceof Double || value instanceof Float) {
            double number = ((Number) value).doubleValue();
            if (number == Math.rint(number) && Math.abs(number) < 1L << 53) return (long) number;
        }
        if (value instanceof Integer) return ((Integer) value).longValue();
        return value;
    }

    public static JSONArray array(String[] values) {
        if (values == null) return null;
        JSONArray array = new JSONArray();
        for (String value : values) array.put(value);
        return array;
    }
}
