package org.bitcoinpurity.pwc.provider;

import java.time.Instant;

/**
 * A paired Client (LOCAL §5.7); {@code claimedDescription} is nullable. {@code remote} is null for a LOCAL pairing;
 * a REMOTE pairing has no {@code peer} process.
 */
public record PairedClient(
        String clientId,
        String claimedName,
        String claimedDescription,
        Instant pairedAt,
        Instant lastConnectedAt,
        PeerInfo peer,
        RemotePeer remote) {}
