package dev.nsh.firebase;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class NshFirebaseBridgeTest {
    @Test
    public void anAppWithoutFirebaseSdksListsNoProduct() {
        assertEquals("[]", NshFirebaseBridge.productList().toString());
        assertEquals("", NshFirebaseBridge.products());
    }
}
