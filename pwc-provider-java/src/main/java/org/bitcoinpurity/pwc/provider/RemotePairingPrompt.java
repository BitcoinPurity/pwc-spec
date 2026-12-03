package org.bitcoinpurity.pwc.provider;

public final class RemotePairingPrompt extends Prompt {
    private final RemotePairingRequest request;

    RemotePairingPrompt(long handle, String text, RemotePairingRequest request) {
        super(handle, text);
        this.request = request;
    }

    public RemotePairingRequest request() {
        return request;
    }

    public void approve() {
        answer(true);
    }
}
