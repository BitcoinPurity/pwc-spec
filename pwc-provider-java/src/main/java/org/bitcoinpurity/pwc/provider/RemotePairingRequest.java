package org.bitcoinpurity.pwc.provider;

import java.util.List;

/**
 * REMOTE §4.2 pairing prompt; the name is a claim. The User compares {@code sas}, 6 digits, with the code the
 * Client shows. {@code clientKey} is the Client's transport public key, 64 hex characters.
 */
public record RemotePairingRequest(String claimedName, List<String> relays, String sas, String clientKey) {
    public RemotePairingRequest {
        relays = List.copyOf(relays);
    }
}
