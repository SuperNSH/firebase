package dev.nsh.firebase;

public final class NshFirebaseException extends RuntimeException {
    public final String code;

    public NshFirebaseException(String code, String message) {
        super(message);
        this.code = code;
    }
}
