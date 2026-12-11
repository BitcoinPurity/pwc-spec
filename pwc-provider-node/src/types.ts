// The records of the SDK. Amounts, counts and heights are safe integers; a nullable value is null.

export type MaybePromise<T> = T | Promise<T>;

export type WalletKind = "software" | "hardware" | "multisig" | "watch_only" | "other";
export type WalletState = "ready" | "locked" | "syncing" | "unavailable";
export type ScriptType = "p2wpkh" | "p2pkh";
export type SyncState = "synced" | "syncing" | "offline" | "unknown";
export type AddressRole = "receive" | "change" | "unknown";
export type AddressState = "unused" | "used" | "unknown";
export type UtxoRestriction = "frozen" | "locked" | "immature" | "unconfirmed" | "unknown";
export type TransactionStatus = "unconfirmed" | "confirmed" | "conflicted" | "replaced" | "dropped" | "unknown";
export type MessageFormat = "bip322-simple" | "bip322-full" | "legacy";
export type GrantStatus = "active" | "revoked" | "expired";

/** Core §10 error codes. */
export type ErrorCode =
  | "INVALID_ARGUMENT"
  | "PAYLOAD_TOO_LARGE"
  | "UNSUPPORTED_METHOD"
  | "UNSUPPORTED_OPERATION"
  | "UNSUPPORTED_PSBT_VERSION"
  | "UNSUPPORTED_SCRIPT"
  | "UNAUTHENTICATED"
  | "PERMISSION_REQUIRED"
  | "PERMISSION_REVOKED"
  | "GRANT_NOT_FOUND"
  | "GRANT_CONSTRAINT_VIOLATED"
  | "USER_REJECTED"
  | "WALLET_LOCKED"
  | "WALLET_NOT_FOUND"
  | "ACCOUNT_NOT_FOUND"
  | "NETWORK_MISMATCH"
  | "NETWORK_UNAVAILABLE"
  | "SYNC_INCOMPLETE"
  | "STATE_UNAVAILABLE"
  | "SIGNER_UNAVAILABLE"
  | "INSUFFICIENT_FUNDS"
  | "POLICY_VIOLATION"
  | "PSBT_VALIDATION_FAILED"
  | "PSBT_CONFLICT"
  | "TRANSACTION_REJECTED"
  | "TRANSACTION_NOT_FOUND"
  | "RESERVATION_NOT_FOUND"
  | "OPERATION_NOT_FOUND"
  | "OPERATION_NOT_CANCELABLE"
  | "OPERATION_EXPIRED"
  | "OPERATION_CANCELED"
  | "IDEMPOTENCY_CONFLICT"
  | "CURSOR_EXPIRED"
  | "RATE_LIMITED"
  | "PROVIDER_UNAVAILABLE"
  | "INTERNAL_ERROR";

/** At most `max` events in each window of `windowMs` milliseconds. */
export type RateLimit = { max: number; windowMs: number };

/** The limits the Provider announces and enforces (API contract). */
export type Limits = {
  maxPageSize: number;
  maxPsbtBytes: number;
  maxCombinePsbts: number;
  maxRawTransactionBytes: number;
  maxMessageBytes: number;
  maxConcurrentOperations: number;
  operationRetentionSeconds: number;
  /** sat/kvB */
  highFeeRate: number;
};

/** The Provider's configuration; durations are milliseconds. */
export type Config = {
  providerName: string;
  providerVersion: string;
  limits: Limits;
  helloTimeoutMs: number;
  authTimeoutMs: number;
  pairingTimeoutMs: number;
  approvalTimeoutMs: number;
  reservationTtlMs: number;
  pairingLimit: RateLimit;
  authFailureLimit: RateLimit;
  authFailureDelayMs: number;
  promptLimit: RateLimit;
  eventBuffer: number;
  /** Clients may pair as delegators, which act on behalf of websites (REMOTE §4.6). */
  delegation: boolean;
};

/** A wallet with all of its accounts, before any grant filtering. */
export type WalletInfo = {
  walletId: string;
  displayName: string;
  network: string;
  kind: WalletKind;
  state: WalletState;
  accountIds: string[];
};

export type AccountInfo = {
  accountId: string;
  walletId: string;
  displayName: string;
  network: string;
  canSign: boolean;
  scriptType: ScriptType;
  /** Account-scoped methods usable with this account (Core §4.2). */
  methods: string[];
};

export type BalanceComponents = {
  confirmedSats: number;
  pendingSelfSats: number;
  pendingExternalSats: number;
  pendingOutgoingSats: number;
  /** Signed. */
  unconfirmedDeltaSats: number;
  spendableSats: number;
  lockedSats: number;
  immatureSats: number;
};

export type SyncStatus = { state: SyncState; tipHeight: number | null };

/** Core §4.3 `Balance`. */
export type Balance = {
  accountId: string;
  network: string;
  components: BalanceComponents;
  updatedAt: Date;
  sync: SyncStatus;
};

/** Core §4.4 `AddressRecord`. */
export type AddressRecord = {
  accountId: string;
  network: string;
  address: string;
  role: AddressRole;
  state: AddressState;
  label: string | null;
};

/** Core §4.5 `Utxo`. */
export type Utxo = {
  txid: string;
  vout: number;
  accountId: string;
  network: string;
  valueSats: number;
  confirmations: number;
  blockHeight: number | null;
  address: string;
  scriptPubKey: Uint8Array;
  spendable: boolean;
  restrictions: UtxoRestriction[];
  isChange: boolean;
};

/** Core §4.6 `TransactionRecord`. */
export type TransactionRecord = {
  accountId: string;
  network: string;
  txid: string;
  status: TransactionStatus;
  confirmations: number;
  blockHeight: number | null;
  firstSeenAt: Date | null;
  confirmedAt: Date | null;
  /** Signed. */
  netChangeSats: number;
  feeSats: number | null;
  replacedByTxid: string | null;
};

/** A transaction output; `txid` is hex in display order. */
export type OutPoint = { txid: string; vout: number };

export type TxOut = { valueSats: number; scriptPubKey: Uint8Array };

/** A payment request for `psbt.create`; `feeRate` is sat/kvB, `selected` null when the wallet selects. */
export type CreateRequest = {
  outputs: TxOut[];
  feeRate: number;
  selected: OutPoint[] | null;
  replaceable: boolean;
};

export type CreatedPsbt = {
  psbt: Uint8Array;
  fee: number;
  vsize: number;
  changeOutputIndexes: number[];
  inputs: OutPoint[];
};

/** A signed PSBT and the indexes of the inputs that gained a signature. */
export type SignedPsbt = { psbt: Uint8Array; signedInputs: number[] };

/** A change in the wallet that the host reports with `Provider.notify` (Core §8.6). */
export type BackendEvent =
  | { type: "wallet.locked"; walletId: string }
  | { type: "wallet.unlocked"; walletId: string }
  | { type: "wallet.syncChanged"; walletId: string }
  | { type: "account.balanceChanged"; accountId: string }
  | { type: "account.transactionChanged"; accountId: string; txid: string; status: TransactionStatus };

/** A connected process as reported by the operating system; either field is null when unknown. */
export type PeerInfo = { pid: number | null; executable: string | null };

/** The Client of a REMOTE pairing: its transport public key, 64 hex characters, and the relays it listens on. */
export type RemotePeer = { clientKey: string; relays: string[] };

/**
 * A website on whose behalf a delegator asks (REMOTE §6.2). The delegator reports `origin`; the wallet cannot check
 * it. `viaClientId` and `viaName`, a claim, are the delegator's: the path the request came through.
 */
export type Delegation = { origin: string; isPrivate: boolean; viaClientId: string; viaName: string };

/**
 * The requesting Client as recorded at pairing; its name is a claim. `remote` is null for a LOCAL pairing.
 * `delegation` is set when a delegator asks on behalf of a website: `clientId` is then the website's delegated
 * principal.
 */
export type Requester = {
  clientId: string;
  claimedName: string;
  peer: PeerInfo;
  remote: RemotePeer | null;
  delegation: Delegation | null;
};

export type GrantConstraints = { maxAmountSatsPerRequest: number | null; validUntil: Date | null };

/** LOCAL §5.3 pairing prompt; the name and description are claims. */
export type PairingRequest = {
  claimedName: string;
  claimedDescription: string | null;
  pairingCode: string;
  peer: PeerInfo;
};

/**
 * REMOTE §4.2 pairing prompt; the name is a claim. The User compares `sas`, 6 digits, with the code the Client
 * shows. `clientKey` is the Client's transport public key, 64 hex characters.
 */
export type RemotePairingRequest = { claimedName: string; relays: string[]; sas: string; clientKey: string };

/** Core §8.1 permission request; unknown wallet and account identifiers have been removed. */
export type PermissionRequest = {
  requester: Requester;
  scopes: string[];
  network: string | null;
  walletIds: string[];
  accountIds: string[];
  expiresAt: Date | null;
  constraints: GrantConstraints | null;
};

/** The User's decision on a permission request; the Provider narrows it to the request (Core §8.1). */
export type GrantChoice = {
  network: string;
  scopes: string[];
  walletIds: string[];
  accountIds: string[];
  expiresAt: Date | null;
  constraints: GrantConstraints | null;
};

/** One output of a transaction to sign, derived from the PSBT; `scriptPubKey` is hex. */
export type OutputSummary = {
  address: string | null;
  scriptPubKey: string;
  amountSats: number;
  toThisAccount: boolean;
};

/** A `psbt.sign` request; every field is computed from the PSBT and the wallet, not from the Client. */
export type PsbtSignRequest = {
  requester: Requester;
  accountId: string;
  network: string;
  inputsToSign: number[];
  inputCount: number;
  outputs: OutputSummary[];
  feeSats: number;
  feeRateSatPerKvb: number;
  psbt: Uint8Array;
};

/** A `message.sign` request with the exact message. */
export type MessageSignRequest = {
  requester: Requester;
  accountId: string;
  network: string;
  address: string;
  message: string;
  format: MessageFormat;
};

/** Core §6 `Grant`. */
export type Grant = {
  grantId: string;
  clientId: string;
  network: string;
  scopes: string[];
  walletIds: string[];
  accountIds: string[];
  createdAt: Date;
  expiresAt: Date | null;
  status: GrantStatus;
  constraints: GrantConstraints | null;
};

/**
 * A paired Client (LOCAL §5.7). `remote` is null for a LOCAL pairing; a REMOTE pairing has no `peer` process.
 * `isDelegator` is true for a REMOTE Client paired as a delegator (REMOTE §4.6).
 */
export type PairedClient = {
  clientId: string;
  claimedName: string;
  claimedDescription: string | null;
  pairedAt: Date;
  lastConnectedAt: Date;
  peer: PeerInfo;
  remote: RemotePeer | null;
  isDelegator: boolean;
};

/** A website for which a delegator holds a delegated principal (REMOTE §6.2). */
export type DelegatedPrincipal = { clientId: string; origin: string; isPrivate: boolean };
