package org.bitcoinpurity.pwc.provider;

public final class RemotePairingPrompt extends Prompt {
    private final RemotePairingRequest request;
    private final boolean delegator;

    RemotePairingPrompt(long handle, String text, RemotePairingRequest request, boolean delegator) {
        super(handle, text);
        this.request = request;
        this.delegator = delegator;
    }

    public RemotePairingRequest request() {
        return request;
    }

    /**
     * The Client asks to act on behalf of websites (REMOTE §4.6). The wallet will trust the website identities it
     * reports, and each website still needs its own permission.
     */
    public boolean isDelegator() {
        return delegator;
    }

    public void approve() {
        answer(true);
    }
}
