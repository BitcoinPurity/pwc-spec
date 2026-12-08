package org.bitcoinpurity.pwc.provider;

/**
 * A relay on {@code 127.0.0.1} for REMOTE Clients on the same computer, such as a browser extension (REMOTE §5.7),
 * served in the background. It keeps no events and refuses web pages. Add its {@link #url()} to the relays of
 * {@link RemoteServer#start}.
 */
public final class LoopbackRelay implements AutoCloseable {
    private final NativeHandle handle;
    private final String url;

    private LoopbackRelay(long handle) {
        this.handle = new NativeHandle(this, handle, Native::loopbackClose);
        this.url = Native.loopbackUrl(handle);
    }

    /**
     * Listens on {@code 127.0.0.1:port}; port 0 takes any free port. Throws {@link EndpointException} of kind
     * {@code IO} when the port is taken.
     */
    public static LoopbackRelay start(int port) throws EndpointException {
        return new LoopbackRelay(Native.loopbackStart(port));
    }

    /** {@code ws://127.0.0.1:<port>}. */
    public String url() {
        return url;
    }

    /** Stops listening and closes every connection; returns once they are closed. */
    @Override
    public void close() {
        handle.close();
    }
}
