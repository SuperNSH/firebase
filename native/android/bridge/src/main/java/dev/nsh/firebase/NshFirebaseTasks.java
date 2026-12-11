package dev.nsh.firebase;

import com.google.android.gms.tasks.Task;

import org.json.JSONObject;

public final class NshFirebaseTasks {
    public interface Value<T> {
        JSONObject of(T result) throws Exception;
    }

    public interface Code {
        String of(Throwable error);
    }

    private NshFirebaseTasks() {}

    public static void finish(Task<?> task, NshFirebaseReply reply, Code code) {
        answer(task, reply, code, ignored -> new JSONObject());
    }

    public static <T> void answer(Task<T> task, NshFirebaseReply reply, Code code, Value<T> value) {
        task.addOnCompleteListener(done -> {
            try {
                if (done.isSuccessful()) {
                    reply.resolve(value.of(done.getResult()));
                } else if (done.isCanceled()) {
                    reply.fail("core/cancelled", "the Firebase SDK cancelled the call");
                } else {
                    reply.fail(code.of(done.getException()), done.getException());
                }
            } catch (Throwable error) {
                reply.fail("core/host-error", error);
            }
        });
    }
}
