package org.json;

public class JSONObject {
    public static final Object NULL = new Object();

    public JSONObject put(String key, Object value) throws JSONException { return this; }
    public JSONObject put(String key, long value) throws JSONException { return this; }
    public JSONObject put(String key, double value) throws JSONException { return this; }
    public JSONObject put(String key, boolean value) throws JSONException { return this; }
    public boolean isNull(String key) { return true; }
    public Object get(String key) throws JSONException { throw new JSONException(); }
    public String getString(String key) throws JSONException { throw new JSONException(); }
    public long getLong(String key) throws JSONException { throw new JSONException(); }
    public double getDouble(String key) throws JSONException { throw new JSONException(); }
    public boolean getBoolean(String key) throws JSONException { throw new JSONException(); }
    public JSONObject getJSONObject(String key) throws JSONException { throw new JSONException(); }
    public JSONArray getJSONArray(String key) throws JSONException { throw new JSONException(); }
}
