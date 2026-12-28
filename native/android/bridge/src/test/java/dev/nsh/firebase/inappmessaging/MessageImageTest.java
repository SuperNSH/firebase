package dev.nsh.firebase.inappmessaging;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class MessageImageTest {
    @Test
    public void aLargeImageIsSampledDownBeforeItIsDecoded() {
        assertEquals(1, MessageImage.sampleSize(2048, 1024));
        assertEquals(2, MessageImage.sampleSize(4096, 100));
        assertEquals(16, MessageImage.sampleSize(100, 30_000));
        assertEquals(1, MessageImage.sampleSize(-1, -1));
    }

    @Test
    public void aMessageWithTextIsShownWhenItsImageCannotBeLoaded() {
        assertTrue(MessageImage.worthShowingWithoutImage(false, "title", null));
        assertTrue(MessageImage.worthShowingWithoutImage(false, null, "body"));
        assertFalse(MessageImage.worthShowingWithoutImage(false, null, null));
        assertFalse(MessageImage.worthShowingWithoutImage(true, "campaign", null));
    }
}
