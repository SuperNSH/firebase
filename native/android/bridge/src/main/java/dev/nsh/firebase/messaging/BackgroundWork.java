package dev.nsh.firebase.messaging;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

final class BackgroundWork {
    static final long LIMIT_MS = 15_000;
    private static final Map<String, BackgroundWork> running = new ConcurrentHashMap<>();

    private final String id;
    private final CountDownLatch latch = new CountDownLatch(2);
    private final AtomicBoolean answered = new AtomicBoolean();
    private final AtomicBoolean finished = new AtomicBoolean();

    private BackgroundWork(String id) {
        this.id = id;
    }

    static BackgroundWork begin(String id) {
        BackgroundWork work = new BackgroundWork(id);
        running.put(id, work);
        return work;
    }

    static boolean answered(String id) {
        BackgroundWork work = running.get(id);
        return work != null && work.count(work.answered);
    }

    static boolean finished(String id) {
        BackgroundWork work = running.get(id);
        return work != null && work.count(work.finished);
    }

    private boolean count(AtomicBoolean party) {
        if (!party.compareAndSet(false, true)) return false;
        latch.countDown();
        return true;
    }

    boolean await(long limitMs) {
        try {
            return latch.await(limitMs, TimeUnit.MILLISECONDS);
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            return false;
        } finally {
            running.remove(id);
        }
    }
}
