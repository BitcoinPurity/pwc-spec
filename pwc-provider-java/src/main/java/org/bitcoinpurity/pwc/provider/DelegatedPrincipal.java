package org.bitcoinpurity.pwc.provider;

/** A website for which a delegator holds a delegated principal (REMOTE §6.2): its {@code clientId} and origin. */
public record DelegatedPrincipal(String clientId, String origin, boolean isPrivate) {}
