// The example of PWC-CLIENT-GUIDE-001 §5.2: a browser extension pairs once with a wallet as a delegator and
// performs the requests of web pages there. test/guide.test.ts runs it against the Rust demo binary.
import { Invitation, PwcError, resume, type Pairing, type Storage } from "../src/index.ts";

/** The extension's own interface, the only place where pairing starts. */
export type PairingScreen = {
  showUri(uri: string): void; // as a QR code and as a link to copy
  compare(sas: string): Promise<boolean>; // true if the User sees the same code in the wallet
};

/** The wallet's pairing: the one in `storage`, or a new one that the User confirms. */
export async function connect(storage: Storage, relays: string[], screen: PairingScreen): Promise<Pairing> {
  const { invitations, pairings } = await resume(storage); // the service worker may have been stopped at any point
  if (pairings[0]) {
    return pairings[0];
  }
  const invitation =
    invitations[0] ?? (await Invitation.start(storage, { name: "Example Extension", relays, delegator: true }));
  screen.showUri(invitation.uri);
  const comparison = await invitation.answer();
  return comparison.confirm(await screen.compare(comparison.sas));
}

/** The document that sent a request, as the browser reports it; never what the page claims. */
export type Sender = { documentId: string; origin: string; private: boolean };

/** Performs a document's request in the wallet, in the delegated session of that document. */
export async function forward(
  wallet: Pairing,
  sessions: Map<string, string>, // documentId to delegateId
  sender: Sender,
  method: string,
  params: Record<string, unknown>,
): Promise<unknown> {
  const open = async () => {
    const { origin, private: isPrivate } = sender;
    const { delegateId } = await wallet.openDelegate({ kind: "web_origin", origin, private: isPrivate });
    sessions.set(sender.documentId, delegateId);
    return delegateId;
  };
  const known = wallet.delegates.find((d) => d.delegateId === sessions.get(sender.documentId));
  try {
    return await wallet.delegated(known?.delegateId ?? (await open()), method, params);
  } catch (e) {
    if (!(known && e instanceof PwcError && e.code === "UNAUTHENTICATED")) {
      throw e;
    }
    // The wallet no longer knows the session, and the library has forgotten it: open another (REMOTE §6.2).
    return wallet.delegated(await open(), method, params);
  }
}

/** Ends the delegated session of a document that navigated, reloaded or was closed (BROWSER §5.1). */
export async function documentEnded(wallet: Pairing, sessions: Map<string, string>, documentId: string) {
  const delegateId = sessions.get(documentId);
  sessions.delete(documentId);
  if (wallet.delegates.some((d) => d.delegateId === delegateId)) {
    await wallet.closeDelegate(delegateId!);
  }
}
