package org.bitcoinpurity.pwc.provider;

/** The requesting Client as recorded at pairing; its name is a claim. {@code remote} is null for a LOCAL pairing. */
public record Requester(String clientId, String claimedName, PeerInfo peer, RemotePeer remote) {}
