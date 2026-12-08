package org.bitcoinpurity.pwc.provider;

/**
 * A website on whose behalf a delegator asks (REMOTE §6.2). The delegator reports {@code origin}; the wallet
 * cannot check it. {@code viaClientId} and {@code viaName}, a claim, are the delegator's: the path the request
 * came through. A private principal is deleted with its grants when its session ends.
 */
public record Delegation(String origin, boolean isPrivate, String viaClientId, String viaName) {}
