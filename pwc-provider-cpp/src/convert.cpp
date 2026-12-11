#include "convert.hpp"

#include <stdexcept>

namespace pwc::provider::detail {

std::uint64_t millis(std::chrono::milliseconds d, const char* name) {
    if (d.count() < 0) throw std::invalid_argument(std::string(name) + " is negative");
    return static_cast<std::uint64_t>(d.count());
}

std::int64_t millis(Timestamp t) { return t.time_since_epoch().count(); }

Timestamp timestamp(std::int64_t ms) { return Timestamp(std::chrono::milliseconds(ms)); }

std::string str(const char* s) { return s ? std::string(s) : std::string(); }

std::optional<std::string> opt_str(const char* s) {
    if (!s) return std::nullopt;
    return std::string(s);
}

std::vector<std::string> strings(pwc_strings s) {
    return items<std::string>(s.items, s.len, [](const char* p) { return str(p); });
}

Bytes bytes(const std::uint8_t* data, std::size_t len) { return len == 0 ? Bytes() : Bytes(data, data + len); }

Bytes bytes(pwc_bytes b) { return bytes(b.data, b.len); }

std::vector<std::uint32_t> u32s(pwc_u32s s) {
    return s.len == 0 ? std::vector<std::uint32_t>() : std::vector<std::uint32_t>(s.items, s.items + s.len);
}

std::vector<OutPoint> outpoints(pwc_outpoints o) {
    return items<OutPoint>(o.items, o.len, [](const pwc_outpoint& p) { return OutPoint{str(p.txid), p.vout}; });
}

std::set<OutPoint> outpoint_set(pwc_outpoints o) {
    auto v = outpoints(o);
    return std::set<OutPoint>(v.begin(), v.end());
}

static std::optional<std::uint32_t> opt_u32(bool has, std::uint32_t v) {
    if (!has) return std::nullopt;
    return v;
}

WalletInfo wallet_info(const pwc_wallet_info& w) {
    return {str(w.wallet_id),
            str(w.display_name),
            str(w.network),
            static_cast<WalletKind>(w.kind),
            static_cast<WalletState>(w.state),
            strings(w.account_ids)};
}

AccountInfo account_info(const pwc_account_info& a) {
    return {str(a.account_id),
            str(a.wallet_id),
            str(a.display_name),
            str(a.network),
            a.can_sign,
            static_cast<ScriptType>(a.script_type),
            strings(a.methods)};
}

Balance balance(const pwc_balance& b) {
    Balance out;
    out.account_id = str(b.account_id);
    out.network = str(b.network);
    out.components = {b.confirmed_sats,          b.pending_self_sats, b.pending_external_sats, b.pending_outgoing_sats,
                      b.unconfirmed_delta_sats, b.spendable_sats,    b.locked_sats,           b.immature_sats};
    out.updated_at = timestamp(b.updated_at_ms);
    out.sync = {static_cast<SyncState>(b.sync_state), opt_u32(b.has_tip_height, b.tip_height)};
    return out;
}

AddressRecord address_record(const pwc_address_record& r) {
    return {str(r.account_id),
            str(r.network),
            str(r.address),
            static_cast<AddressRole>(r.role),
            static_cast<AddressState>(r.state),
            opt_str(r.label)};
}

Utxo utxo(const pwc_utxo& u) {
    Utxo out;
    out.txid = str(u.txid);
    out.vout = u.vout;
    out.account_id = str(u.account_id);
    out.network = str(u.network);
    out.value_sats = u.value_sats;
    out.confirmations = u.confirmations;
    out.block_height = opt_u32(u.has_block_height, u.block_height);
    out.address = str(u.address);
    out.script_pub_key = bytes(u.script_pub_key);
    out.spendable = u.spendable;
    for (std::size_t i = 0; i < u.restrictions_len; ++i)
        out.restrictions.push_back(static_cast<UtxoRestriction>(u.restrictions[i]));
    out.is_change = u.is_change;
    return out;
}

TransactionRecord transaction_record(const pwc_transaction_record& r) {
    TransactionRecord out;
    out.account_id = str(r.account_id);
    out.network = str(r.network);
    out.txid = str(r.txid);
    out.status = static_cast<TransactionStatus>(r.status);
    out.confirmations = r.confirmations;
    out.block_height = opt_u32(r.has_block_height, r.block_height);
    if (r.has_first_seen_at) out.first_seen_at = timestamp(r.first_seen_at_ms);
    if (r.has_confirmed_at) out.confirmed_at = timestamp(r.confirmed_at_ms);
    out.net_change_sats = r.net_change_sats;
    if (r.has_fee_sats) out.fee_sats = r.fee_sats;
    out.replaced_by_txid = opt_str(r.replaced_by_txid);
    return out;
}

TxOut txout(const pwc_txout& t) { return {t.value_sats, bytes(t.script_pub_key)}; }

CreateRequest create_request(const pwc_create_request& r) {
    CreateRequest out;
    out.outputs = items<TxOut>(r.outputs, r.outputs_len, [](const pwc_txout& t) { return txout(t); });
    out.fee_rate = r.fee_rate;
    if (r.has_selected) out.selected = outpoints(r.selected);
    out.replaceable = r.replaceable;
    return out;
}

CreatedPsbt created_psbt(const pwc_created_psbt& c) {
    return {bytes(c.psbt), c.fee, c.vsize, u32s(c.change_output_indexes), outpoints(c.inputs)};
}

SignedPsbt signed_psbt(const pwc_signed_psbt& s) { return {bytes(s.psbt), u32s(s.signed_inputs)}; }

PeerInfo peer_info(const pwc_peer_info& p) {
    PeerInfo out;
    if (p.has_pid) out.pid = p.pid;
    out.executable = opt_str(p.executable);
    return out;
}

std::optional<RemotePeer> remote_peer(const pwc_remote_peer* p) {
    if (!p) return std::nullopt;
    return RemotePeer{str(p->client_key), strings(p->relays)};
}

std::optional<GrantConstraints> constraints(const pwc_grant_constraints* c) {
    if (!c) return std::nullopt;
    GrantConstraints out;
    if (c->has_max_amount_sats_per_request) out.max_amount_sats_per_request = c->max_amount_sats_per_request;
    if (c->has_valid_until) out.valid_until = timestamp(c->valid_until_ms);
    return out;
}

Requester requester(const pwc_requester& r) {
    Requester out;
    out.client_id = str(r.client_id);
    out.claimed_name = str(r.claimed_name);
    out.peer = peer_info(r.peer);
    out.remote = remote_peer(r.remote);
    if (r.delegation) {
        const pwc_delegation& d = *r.delegation;
        out.delegation = Delegation{str(d.origin), d.is_private, str(d.via_client_id), str(d.via_name)};
    }
    return out;
}

PairedClient paired_client(const pwc_paired_client& c) {
    PairedClient out;
    out.client_id = str(c.client_id);
    out.claimed_name = str(c.claimed_name);
    out.claimed_description = opt_str(c.claimed_description);
    out.paired_at = timestamp(c.paired_at_ms);
    out.last_connected_at = timestamp(c.last_connected_at_ms);
    out.peer = peer_info(c.peer);
    out.remote = remote_peer(c.remote);
    out.is_delegator = c.delegator;
    return out;
}

// ---------------------------------------------------------------------------------------------------------------
// Views

pwc_strings Views::strings(const std::vector<std::string>& v) {
    std::vector<const char*> ptrs;
    for (const std::string& s : v) ptrs.push_back(s.c_str());
    auto* p = keep(std::move(ptrs));
    return {p->data(), p->size()};
}

pwc_bytes Views::bytes(const Bytes& b) { return {b.data(), b.size()}; }

pwc_u32s Views::u32s(const std::vector<std::uint32_t>& v) { return {v.data(), v.size()}; }

pwc_outpoint Views::outpoint(const OutPoint& o) { return {o.txid.c_str(), o.vout}; }

pwc_txout Views::txout(const TxOut& t) { return {t.value_sats, bytes(t.script_pub_key)}; }

const pwc_grant_constraints* Views::constraints(const std::optional<GrantConstraints>& c) {
    if (!c) return nullptr;
    pwc_grant_constraints v{};
    v.has_max_amount_sats_per_request = c->max_amount_sats_per_request.has_value();
    v.max_amount_sats_per_request = c->max_amount_sats_per_request.value_or(0);
    v.has_valid_until = c->valid_until.has_value();
    v.valid_until_ms = c->valid_until ? millis(*c->valid_until) : 0;
    return keep(v);
}

pwc_wallet_info Views::wallet_info(const WalletInfo& w) {
    return {w.wallet_id.c_str(), w.display_name.c_str(), w.network.c_str(),
            c_enum(w.kind),      c_enum(w.state),        strings(w.account_ids)};
}

pwc_account_info Views::account_info(const AccountInfo& a) {
    return {a.account_id.c_str(), a.wallet_id.c_str(), a.display_name.c_str(), a.network.c_str(),
            a.can_sign,           c_enum(a.script_type), strings(a.methods)};
}

pwc_balance Views::balance(const Balance& b) {
    const BalanceComponents& c = b.components;
    pwc_balance v{};
    v.account_id = b.account_id.c_str();
    v.network = b.network.c_str();
    v.confirmed_sats = c.confirmed_sats;
    v.pending_self_sats = c.pending_self_sats;
    v.pending_external_sats = c.pending_external_sats;
    v.pending_outgoing_sats = c.pending_outgoing_sats;
    v.unconfirmed_delta_sats = c.unconfirmed_delta_sats;
    v.spendable_sats = c.spendable_sats;
    v.locked_sats = c.locked_sats;
    v.immature_sats = c.immature_sats;
    v.updated_at_ms = millis(b.updated_at);
    v.sync_state = c_enum(b.sync.state);
    v.has_tip_height = b.sync.tip_height.has_value();
    v.tip_height = b.sync.tip_height.value_or(0);
    return v;
}

pwc_address_record Views::address_record(const AddressRecord& r) {
    return {r.account_id.c_str(), r.network.c_str(), r.address.c_str(),
            c_enum(r.role),       c_enum(r.state),   r.label ? r.label->c_str() : nullptr};
}

pwc_utxo Views::utxo(const Utxo& u) {
    std::vector<pwc_utxo_restriction> restrictions;
    for (UtxoRestriction r : u.restrictions) restrictions.push_back(c_enum(r));
    auto* kept = keep(std::move(restrictions));
    pwc_utxo v{};
    v.txid = u.txid.c_str();
    v.vout = u.vout;
    v.account_id = u.account_id.c_str();
    v.network = u.network.c_str();
    v.value_sats = u.value_sats;
    v.confirmations = u.confirmations;
    v.has_block_height = u.block_height.has_value();
    v.block_height = u.block_height.value_or(0);
    v.address = u.address.c_str();
    v.script_pub_key = bytes(u.script_pub_key);
    v.spendable = u.spendable;
    v.restrictions = kept->data();
    v.restrictions_len = kept->size();
    v.is_change = u.is_change;
    return v;
}

pwc_transaction_record Views::transaction_record(const TransactionRecord& r) {
    pwc_transaction_record v{};
    v.account_id = r.account_id.c_str();
    v.network = r.network.c_str();
    v.txid = r.txid.c_str();
    v.status = c_enum(r.status);
    v.confirmations = r.confirmations;
    v.has_block_height = r.block_height.has_value();
    v.block_height = r.block_height.value_or(0);
    v.has_first_seen_at = r.first_seen_at.has_value();
    v.first_seen_at_ms = r.first_seen_at ? millis(*r.first_seen_at) : 0;
    v.has_confirmed_at = r.confirmed_at.has_value();
    v.confirmed_at_ms = r.confirmed_at ? millis(*r.confirmed_at) : 0;
    v.net_change_sats = r.net_change_sats;
    v.has_fee_sats = r.fee_sats.has_value();
    v.fee_sats = r.fee_sats.value_or(0);
    v.replaced_by_txid = r.replaced_by_txid ? r.replaced_by_txid->c_str() : nullptr;
    return v;
}

pwc_create_request Views::create_request(const CreateRequest& r) {
    std::vector<pwc_txout> outputs;
    for (const TxOut& t : r.outputs) outputs.push_back(txout(t));
    auto* kept = keep(std::move(outputs));
    pwc_create_request v{};
    v.outputs = kept->data();
    v.outputs_len = kept->size();
    v.fee_rate = r.fee_rate;
    v.has_selected = r.selected.has_value();
    if (r.selected) v.selected = outpoints(*r.selected);
    v.replaceable = r.replaceable;
    return v;
}

pwc_created_psbt Views::created_psbt(const CreatedPsbt& c) {
    return {bytes(c.psbt), c.fee, c.vsize, u32s(c.change_output_indexes), outpoints(c.inputs)};
}

pwc_signed_psbt Views::signed_psbt(const SignedPsbt& s) { return {bytes(s.psbt), u32s(s.signed_inputs)}; }

}  // namespace pwc::provider::detail
