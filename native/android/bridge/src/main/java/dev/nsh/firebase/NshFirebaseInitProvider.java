package dev.nsh.firebase;

import android.app.Application;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;

public final class NshFirebaseInitProvider extends ContentProvider {
    @Override
    public boolean onCreate() {
        Context context = getContext();
        Context application = context == null ? null : context.getApplicationContext();
        if (application instanceof Application) {
            ((Application) application).registerActivityLifecycleCallbacks(new NshFirebaseActivities());
        }
        return true;
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] values, String order) {
        return null;
    }

    @Override
    public String getType(Uri uri) {
        return null;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] values) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionValues) {
        return 0;
    }
}
