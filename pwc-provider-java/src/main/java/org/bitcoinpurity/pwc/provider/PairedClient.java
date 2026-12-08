package org.bitcoinpurity.pwc.provider;

import java.time.Instant;

/**
 * A paired Client (LOCAL §5.7); {@code claimedDescription} is nullable. {@code remote} is null for a LOCAL pairing;
 * a REMOTE pairing has no {@code peer} process. {@code isDelegator} is true for a REMOTE Client paired as a
 * delegator (REMOTE §4.6), whose websites {@link Provider#delegatedPrincipals} lists.
 */
public record PairedClient(
        String clientId,
        String claimedName,
        String claimedDescription,
        Instant pairedAt,
        Instant lastConnectedAt,
        PeerInfo peer,
        RemotePeer remote,
        boolean isDelegator) {}
