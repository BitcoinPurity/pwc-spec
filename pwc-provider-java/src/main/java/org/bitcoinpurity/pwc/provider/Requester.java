package org.bitcoinpurity.pwc.provider;

/**
 * The requesting Client as recorded at pairing; its name is a claim. {@code remote} is null for a LOCAL pairing.
 * {@code delegation} is set when a delegator asks on behalf of a website: {@code clientId} is then the website's
 * delegated principal, and {@code claimedName} the delegator's.
 */
public record Requester(String clientId, String claimedName, PeerInfo peer, RemotePeer remote, Delegation delegation) {}
