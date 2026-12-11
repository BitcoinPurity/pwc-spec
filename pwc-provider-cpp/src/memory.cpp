#include "convert.hpp"

namespace pwc::provider {

using detail::check;

std::shared_ptr<MemoryBackend> MemoryBackend::demo() {
    pwc_memory* handle = pwc_memory_demo();
    if (!handle) throw std::runtime_error("pwc-provider could not create the in-memory backend");
    return std::shared_ptr<MemoryBackend>(new MemoryBackend(handle));
}

MemoryBackend::~MemoryBackend() { pwc_memory_free(handle_); }

std::string MemoryBackend::add_wallet(const std::string& wallet_id, const std::string& name,
                                      const std::string& network, WalletKind kind) {
    check(pwc_memory_add_wallet(handle_, wallet_id.c_str(), name.c_str(), network.c_str(), detail::c_enum(kind)));
    return wallet_id;
}

std::string MemoryBackend::add_account(const std::string& wallet_id, const std::string& account_id,
                                       const std::string& name, ScriptType script_type, bool can_sign) {
    check(pwc_memory_add_account(handle_, wallet_id.c_str(), account_id.c_str(), name.c_str(),
                                 detail::c_enum(script_type), can_sign));
    return account_id;
}

void MemoryBackend::set_wallet_state(const std::string& wallet_id, WalletState state) {
    check(pwc_memory_set_wallet_state(handle_, wallet_id.c_str(), detail::c_enum(state)));
}

std::string MemoryBackend::receive(const std::string& account_id, std::uint64_t value, std::uint32_t confirmations) {
    char txid[PWC_TXID_SIZE];
    check(pwc_memory_receive(handle_, account_id.c_str(), value, confirmations, txid));
    return txid;
}

std::string MemoryBackend::receive_coinbase(const std::string& account_id, std::uint64_t value,
                                            std::uint32_t confirmations) {
    char txid[PWC_TXID_SIZE];
    check(pwc_memory_receive_coinbase(handle_, account_id.c_str(), value, confirmations, txid));
    return txid;
}

std::string MemoryBackend::receive_conflicting(const std::string& account_id, const std::string& txid,
                                               std::uint64_t value) {
    char out[PWC_TXID_SIZE];
    check(pwc_memory_receive_conflicting(handle_, account_id.c_str(), txid.c_str(), value, out));
    return out;
}

void MemoryBackend::replace(const std::string& network, const std::string& txid, const std::string& by) {
    check(pwc_memory_replace(handle_, network.c_str(), txid.c_str(), by.c_str()));
}

void MemoryBackend::drop_pending(const std::string& network, const std::string& txid) {
    check(pwc_memory_drop_pending(handle_, network.c_str(), txid.c_str()));
}

void MemoryBackend::mine(const std::string& network, std::uint32_t blocks) {
    check(pwc_memory_mine(handle_, network.c_str(), blocks));
}

void MemoryBackend::reorg(const std::string& network, std::uint32_t depth) {
    check(pwc_memory_reorg(handle_, network.c_str(), depth));
}

void MemoryBackend::set_offline(const std::string& network, bool offline) {
    check(pwc_memory_set_offline(handle_, network.c_str(), offline));
}

void MemoryBackend::set_fee_estimate(const std::string& network, std::optional<std::uint64_t> sat_per_kvb) {
    check(pwc_memory_set_fee_estimate(handle_, network.c_str(), sat_per_kvb.has_value(), sat_per_kvb.value_or(0)));
}

std::string MemoryBackend::spend_by_user(const std::string& account_id, const OutPoint& outpoint,
                                         std::uint64_t value) {
    pwc_outpoint o{outpoint.txid.c_str(), outpoint.vout};
    char txid[PWC_TXID_SIZE];
    check(pwc_memory_spend_by_user(handle_, account_id.c_str(), &o, value, txid));
    return txid;
}

std::uint32_t MemoryBackend::tip(const std::string& network) {
    std::uint32_t tip = 0;
    check(pwc_memory_tip(handle_, network.c_str(), &tip));
    return tip;
}

// ---------------------------------------------------------------------------------------------------------------
// Backend methods: each C result is converted inside its callback.

namespace {

template <class T>
void put(void* ctx, T value) {
    *static_cast<T*>(ctx) = std::move(value);
}

}  // namespace

std::vector<WalletInfo> MemoryBackend::wallets() {
    std::vector<WalletInfo> out;
    check(pwc_memory_wallets(handle_, &out, [](void* ctx, const pwc_wallet_info* p, std::size_t len) {
        put(ctx, detail::items<WalletInfo>(p, len, detail::wallet_info));
    }));
    return out;
}

std::optional<AccountInfo> MemoryBackend::account(const std::string& account_id) {
    std::optional<AccountInfo> out;
    check(pwc_memory_account(handle_, account_id.c_str(), &out, [](void* ctx, const pwc_account_info* a) {
        put(ctx, std::optional<AccountInfo>(detail::account_info(*a)));
    }));
    return out;
}

Balance MemoryBackend::balance(const std::string& account_id, const std::set<OutPoint>& reserved) {
    detail::Views v;
    Balance out;
    check(pwc_memory_balance(handle_, account_id.c_str(), v.outpoints(reserved), &out,
                             [](void* ctx, const pwc_balance* b) { put(ctx, detail::balance(*b)); }));
    return out;
}

AddressRecord MemoryBackend::receive_address(const std::string& account_id) {
    AddressRecord out;
    check(pwc_memory_receive_address(handle_, account_id.c_str(), &out, [](void* ctx, const pwc_address_record* r) {
        put(ctx, detail::address_record(*r));
    }));
    return out;
}

AddressRecord MemoryBackend::create_address(const std::string& account_id, const std::optional<std::string>& label) {
    AddressRecord out;
    check(pwc_memory_create_address(handle_, account_id.c_str(), label ? label->c_str() : nullptr, &out,
                                    [](void* ctx, const pwc_address_record* r) { put(ctx, detail::address_record(*r)); }));
    return out;
}

std::vector<AddressRecord> MemoryBackend::addresses(const std::string& account_id) {
    std::vector<AddressRecord> out;
    check(pwc_memory_addresses(handle_, account_id.c_str(), &out,
                               [](void* ctx, const pwc_address_record* p, std::size_t len) {
                                   put(ctx, detail::items<AddressRecord>(p, len, detail::address_record));
                               }));
    return out;
}

std::vector<Utxo> MemoryBackend::utxos(const std::string& account_id, const std::set<OutPoint>& reserved) {
    detail::Views v;
    std::vector<Utxo> out;
    check(pwc_memory_utxos(handle_, account_id.c_str(), v.outpoints(reserved), &out,
                           [](void* ctx, const pwc_utxo* p, std::size_t len) {
                               put(ctx, detail::items<Utxo>(p, len, detail::utxo));
                           }));
    return out;
}

std::vector<TransactionRecord> MemoryBackend::transactions(const std::string& account_id) {
    std::vector<TransactionRecord> out;
    check(pwc_memory_transactions(handle_, account_id.c_str(), &out,
                                  [](void* ctx, const pwc_transaction_record* p, std::size_t len) {
                                      put(ctx, detail::items<TransactionRecord>(p, len, detail::transaction_record));
                                  }));
    return out;
}

bool MemoryBackend::owns_script(const std::string& account_id, const Bytes& script_pub_key) {
    bool owns = false;
    check(pwc_memory_owns_script(handle_, account_id.c_str(), {script_pub_key.data(), script_pub_key.size()}, &owns));
    return owns;
}

bool MemoryBackend::is_unspent(const std::string& account_id, const OutPoint& outpoint) {
    pwc_outpoint o{outpoint.txid.c_str(), outpoint.vout};
    bool unspent = false;
    check(pwc_memory_is_unspent(handle_, account_id.c_str(), &o, &unspent));
    return unspent;
}

std::optional<std::uint64_t> MemoryBackend::fee_estimate(const std::string& network, std::uint64_t target_blocks) {
    bool has = false;
    std::uint64_t fee = 0;
    check(pwc_memory_fee_estimate(handle_, network.c_str(), target_blocks, &has, &fee));
    if (!has) return std::nullopt;
    return fee;
}

CreatedPsbt MemoryBackend::create_psbt(const std::string& account_id, const CreateRequest& request,
                                       const std::set<OutPoint>& excluded) {
    detail::Views v;
    pwc_create_request r = v.create_request(request);
    CreatedPsbt out;
    check(pwc_memory_create_psbt(handle_, account_id.c_str(), &r, v.outpoints(excluded), &out,
                                 [](void* ctx, const pwc_created_psbt* c) { put(ctx, detail::created_psbt(*c)); }));
    return out;
}

std::optional<TxOut> MemoryBackend::owned_output(const std::string& account_id, const OutPoint& outpoint) {
    pwc_outpoint o{outpoint.txid.c_str(), outpoint.vout};
    std::optional<TxOut> out;
    check(pwc_memory_owned_output(handle_, account_id.c_str(), &o, &out, [](void* ctx, const pwc_txout* t) {
        put(ctx, std::optional<TxOut>(detail::txout(*t)));
    }));
    return out;
}

SignedPsbt MemoryBackend::sign_psbt(const std::string& account_id, const Bytes& psbt,
                                    const std::vector<std::uint32_t>& inputs) {
    SignedPsbt out;
    check(pwc_memory_sign_psbt(handle_, account_id.c_str(), {psbt.data(), psbt.size()}, {inputs.data(), inputs.size()},
                               &out, [](void* ctx, const pwc_signed_psbt* s) { put(ctx, detail::signed_psbt(*s)); }));
    return out;
}

Bytes MemoryBackend::sign_message(const std::string& account_id, const Bytes& script_pub_key,
                                  const std::string& message, MessageFormat format) {
    Bytes out;
    check(pwc_memory_sign_message(handle_, account_id.c_str(), {script_pub_key.data(), script_pub_key.size()},
                                  {message.data(), message.size()}, detail::c_enum(format), &out,
                                  [](void* ctx, const std::uint8_t* data, std::size_t len) {
                                      put(ctx, detail::bytes(data, len));
                                  }));
    return out;
}

std::string MemoryBackend::broadcast(const std::string& network, const Bytes& transaction) {
    char txid[PWC_TXID_SIZE];
    check(pwc_memory_broadcast(handle_, network.c_str(), {transaction.data(), transaction.size()}, txid));
    return txid;
}

}  // namespace pwc::provider
