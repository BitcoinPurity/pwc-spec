package org.bitcoinpurity.pwc.provider;

import java.lang.ref.Reference;
import java.util.List;

/**
 * Serves a Provider to Clients on other devices through Nostr relays (PWC-TRANSPORT-REMOTE-001) in the
 * background. Keep at most one per Provider.
 */
public final class RemoteServer implements AutoCloseable {
    private final NativeHandle handle;

    private RemoteServer(long handle) {
        this.handle = new NativeHandle(this, handle, Native::remoteClose);
    }

    /** Starts with {@link LocalServer#PROVIDER_ID}. */
    public static RemoteServer start(Provider provider, List<String> relays) throws RemoteException {
        return start(provider, LocalServer.PROVIDER_ID, relays);
    }

    /**
     * Serves the pairings in the Provider's state and lets it make new ones. {@code relays} are the relays the
     * Provider listens on for new pairings, at most 8: {@code wss:} URLs, or {@code ws:} URLs on a loopback host
     * such as that of a {@link LoopbackRelay}. An existing pairing keeps the relays it was made with.
     */
    public static RemoteServer start(Provider provider, String providerId, List<String> relays)
            throws RemoteException {
        try {
            return new RemoteServer(Native.remoteStart(provider.handle(), providerId, relays));
        } finally {
            Reference.reachabilityFence(provider);
        }
    }

    /**
     * Pairs with the Client whose {@code pwc-remote:} URI the User scanned or opened. The {@link PromptHandler}
     * receives a {@link RemotePairingPrompt}; this method returns once it is approved and the Client was told,
     * and throws when the pairing is refused, expires or cannot be delivered. It throws
     * {@link IllegalStateException} if the server is closed meanwhile.
     */
    public PairedClient pair(String uri) throws RemoteException {
        try {
            return Native.remotePair(handle.get(), uri);
        } finally {
            Reference.reachabilityFence(this);
        }
    }

    /** Closes the relay connections. The pairings stay in the Provider's state for the next {@link #start}. */
    @Override
    public void close() {
        handle.close();
    }
}
