// PWC Client over REMOTE for web pages, Manifest V3 service workers and Node.js.
import { Invitation, type InvitationRecord } from "./invitation.ts";
import { Pairing, type PairingRecord } from "./pairing.ts";
import { deleteRecord, listRecords, loadRecord, type Storage } from "./storage.ts";

export { ClientError, PwcError, RpcError, type ClientErrorCode } from "./errors.ts";
export { Comparison, Invitation, type InvitationOptions } from "./invitation.ts";
export { Pairing, type Delegate, type DelegatePrincipal, type PwcEvent } from "./pairing.ts";
export type { Storage } from "./storage.ts";

/** The open invitations and the pairings of `storage`, which listen on their relays again. */
export async function resume(storage: Storage): Promise<{ invitations: Invitation[]; pairings: Pairing[] }> {
  const index = await listRecords(storage);
  const invitations: Invitation[] = [];
  for (const id of index.invitation) {
    const record = await loadRecord<InvitationRecord>(storage, "invitation", id);
    if (record && !record.answer && Date.now() >= record.expires) {
      await deleteRecord(storage, "invitation", id);
    } else if (record) {
      invitations.push(new Invitation(storage, id, record));
    }
  }
  const pairings: Pairing[] = [];
  for (const id of index.pairing) {
    const record = await loadRecord<PairingRecord>(storage, "pairing", id);
    if (record) {
      pairings.push(new Pairing(storage, id, record));
    }
  }
  return { invitations, pairings };
}
