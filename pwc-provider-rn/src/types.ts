// The records of the package. Amounts, counts and heights are safe integers; an absent value is undefined.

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

export type SyncStatus = { state: SyncState; tipHeight?: number };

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
  label?: string;
};

/** Core §4.5 `Utxo`. */
export type Utxo = {
  txid: string;
  vout: number;
  accountId: string;
  network: string;
  valueSats: number;
  confirmations: number;
  blockHeight?: number;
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
  blockHeight?: number;
  firstSeenAt?: Date;
  confirmedAt?: Date;
  /** Signed. */
  netChangeSats: number;
  feeSats?: number;
  replacedByTxid?: string;
};

/** A transaction output; `txid` is hex in display order. */
export type OutPoint = { txid: string; vout: number };

export type TxOut = { valueSats: number; scriptPubKey: Uint8Array };

/** A payment request for `psbt.create`; `feeRate` is sat/kvB, `selected` absent when the wallet selects. */
export type CreateRequest = {
  outputs: TxOut[];
  feeRate: number;
  selected?: OutPoint[];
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
