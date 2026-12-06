package org.bitcoinpurity.pwc.provider;

import java.util.List;

/** The Client of a REMOTE pairing: its transport public key, 64 hex characters, and the relays it listens on. */
public record RemotePeer(String clientKey, List<String> relays) {
    public RemotePeer {
        relays = List.copyOf(relays);
    }
}
