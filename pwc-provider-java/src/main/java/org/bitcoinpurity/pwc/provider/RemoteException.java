package org.bitcoinpurity.pwc.provider;

/** The REMOTE transport could not start, or a pairing was not made. */
public final class RemoteException extends Exception {
    private static final long serialVersionUID = 1L;

    public enum Kind {
        /**
         * A relay is not a {@code wss:} URL or a {@code ws:} URL on a loopback host, or the list is empty or too
         * long.
         */
        INVALID_RELAY,
        /** The pairing URI is malformed or of a version this Provider does not support. */
        INVALID_URI,
        /** The User refused the pairing. */
        REFUSED,
        /** The pairing prompt was not answered in time. */
        EXPIRED,
        /** None of the Client's relays took the answer. */
        RELAY_UNAVAILABLE,
        /** The Client asked to act on behalf of websites, and delegation is off. */
        DELEGATION_DISABLED
    }

    private final Kind kind;

    RemoteException(Kind kind, String message) {
        super(message);
        this.kind = kind;
    }

    public Kind kind() {
        return kind;
    }
}
