package org.bitcoinpurity.pwc.provider;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.net.ConnectException;
import java.net.Socket;
import java.net.URI;
import org.junit.jupiter.api.Test;

class LoopbackRelayTest {
    @Test
    void listensOn127001UntilClosed() throws Exception {
        LoopbackRelay relay = LoopbackRelay.start(0);
        String url = relay.url();
        assertTrue(url.matches("ws://127\\.0\\.0\\.1:[0-9]+"), url);
        int port = URI.create(url).getPort();
        try (Socket s = new Socket("127.0.0.1", port)) {
            assertTrue(s.isConnected());
        }
        relay.close();
        relay.close();
        assertEquals(url, relay.url());
        assertThrows(ConnectException.class, () -> new Socket("127.0.0.1", port).close());
    }

    @Test
    void aTakenPortThrowsEndpointException() throws Exception {
        try (LoopbackRelay relay = LoopbackRelay.start(0)) {
            int port = URI.create(relay.url()).getPort();
            EndpointException e = assertThrows(EndpointException.class, () -> LoopbackRelay.start(port));
            assertEquals(EndpointException.Kind.IO, e.kind());
            assertTrue(e.getMessage().contains(Integer.toString(port)), e.getMessage());
        }
    }

    @Test
    void anInvalidPortIsRefused() {
        assertThrows(IllegalArgumentException.class, () -> LoopbackRelay.start(-1));
        assertThrows(IllegalArgumentException.class, () -> LoopbackRelay.start(65536));
    }
}
