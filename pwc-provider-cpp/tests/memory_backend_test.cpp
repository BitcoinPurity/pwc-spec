#include <gtest/gtest.h>

#include <algorithm>

#include "support/harness.hpp"

namespace pwc::test {
namespace {

const std::string WPKH = "a-regtest-wpkh";
const std::string PKH = "a-regtest-pkh";

// The unsigned transaction of a version 0 PSBT: the value of its first global key-value pair.
Bytes unsigned_tx(const Bytes& psbt) {
    std::size_t pos = 5;
    std::size_t key_length = psbt[pos++];
    pos += key_length;
    std::size_t first = psbt[pos++];
    std::size_t length = first;
    if (first == 0xfd) {
        length = psbt[pos] | static_cast<std::size_t>(psbt[pos + 1]) << 8;
        pos += 2;
    }
    return Bytes(psbt.begin() + static_cast<std::ptrdiff_t>(pos), psbt.begin() + static_cast<std::ptrdiff_t>(pos + length));
}

TransactionRecord record(MemoryBackend& m, const std::string& txid) {
    auto txs = m.transactions(WPKH);
    auto it = std::find_if(txs.begin(), txs.end(), [&](const TransactionRecord& t) { return t.txid == txid; });
    if (it == txs.end()) throw std::runtime_error("no transaction " + txid);
    return *it;
}

template <class F>
PwcError pwc_error(F f) {
    try {
        f();
    } catch (const PwcError& e) {
        return e;
    }
    throw std::runtime_error("no PwcError");
}

TEST(MemoryBackendTest, Inventory) {
    auto m = MemoryBackend::demo();
    EXPECT_EQ(6u, m->wallets().size());
    auto main = m->wallet("w-regtest-main");
    ASSERT_TRUE(main.has_value());
    EXPECT_EQ("w-regtest-main", main->wallet_id);
    EXPECT_EQ("Main wallet", main->display_name);
    EXPECT_EQ("regtest", main->network);
    EXPECT_EQ(WalletKind::Software, main->kind);
    EXPECT_EQ(WalletState::Ready, main->state);
    EXPECT_EQ((std::vector<std::string>{WPKH, PKH}), main->account_ids);
    EXPECT_EQ(WalletKind::WatchOnly, m->wallet("w-regtest-watch")->kind);
    EXPECT_FALSE(m->wallet("no-such-wallet").has_value());

    auto a = m->account(WPKH);
    ASSERT_TRUE(a.has_value());
    EXPECT_EQ("w-regtest-main", a->wallet_id);
    EXPECT_EQ("Savings", a->display_name);
    EXPECT_TRUE(a->can_sign);
    EXPECT_EQ(ScriptType::P2wpkh, a->script_type);
    auto has = [](const std::vector<std::string>& v, const std::string& s) {
        return std::find(v.begin(), v.end(), s) != v.end();
    };
    EXPECT_TRUE(has(a->methods, "psbt.sign"));
    EXPECT_FALSE(has(m->account("a-regtest-watch")->methods, "psbt.sign"));
    EXPECT_EQ(ScriptType::P2pkh, m->account(PKH)->script_type);
    EXPECT_FALSE(m->account("no-such-account").has_value());
}

TEST(MemoryBackendTest, BalancesAddressesUtxosAndTransactions) {
    auto m = MemoryBackend::demo();
    Balance b = m->balance(WPKH, {});
    EXPECT_EQ(WPKH, b.account_id);
    EXPECT_EQ("regtest", b.network);
    EXPECT_EQ(1500000u, b.components.confirmed_sats);
    EXPECT_EQ(0u, b.components.pending_self_sats);
    EXPECT_EQ(0u, b.components.pending_external_sats);
    EXPECT_EQ(0u, b.components.pending_outgoing_sats);
    EXPECT_EQ(0, b.components.unconfirmed_delta_sats);
    EXPECT_EQ(1500000u, b.components.spendable_sats);
    EXPECT_EQ(0u, b.components.locked_sats);
    EXPECT_EQ(0u, b.components.immature_sats);
    EXPECT_EQ(SyncState::Synced, b.sync.state);
    EXPECT_EQ(std::optional<std::uint32_t>(1000), b.sync.tip_height);
    EXPECT_LT(std::chrono::abs(std::chrono::system_clock::now() - b.updated_at), std::chrono::minutes(1));

    AddressRecord receive = m->receive_address(WPKH);
    EXPECT_EQ(AddressRole::Receive, receive.role);
    EXPECT_EQ(0u, receive.address.rfind("bcrt1q", 0)) << receive.address;
    AddressRecord created = m->create_address(WPKH, std::string("Invoice 7"));
    EXPECT_EQ(std::optional<std::string>("Invoice 7"), created.label);
    EXPECT_EQ(AddressState::Unused, created.state);
    auto all = m->addresses(WPKH);
    EXPECT_TRUE(std::any_of(all.begin(), all.end(), [&](const AddressRecord& r) {
        return r.address == created.address && r.label == created.label;
    }));
    EXPECT_FALSE(m->create_address(WPKH, std::nullopt).label.has_value());

    auto utxos = m->utxos(WPKH, {});
    ASSERT_EQ(2u, utxos.size());
    auto u = *std::find_if(utxos.begin(), utxos.end(), [](const Utxo& x) { return x.value_sats == 1000000; });
    EXPECT_EQ(6u, u.confirmations);
    EXPECT_EQ(std::optional<std::uint32_t>(995), u.block_height);
    EXPECT_TRUE(u.spendable);
    EXPECT_TRUE(u.restrictions.empty());
    EXPECT_FALSE(u.is_change);
    EXPECT_TRUE(m->owns_script(WPKH, u.script_pub_key));
    EXPECT_FALSE(m->owns_script(PKH, u.script_pub_key));
    OutPoint outpoint{u.txid, u.vout};
    EXPECT_TRUE(m->is_unspent(WPKH, outpoint));
    auto owned = m->owned_output(WPKH, outpoint);
    ASSERT_TRUE(owned.has_value());
    EXPECT_EQ(1000000u, owned->value_sats);
    EXPECT_EQ(u.script_pub_key, owned->script_pub_key);
    EXPECT_FALSE(m->owned_output(PKH, outpoint).has_value());

    auto reserved = m->utxos(WPKH, {outpoint});
    auto r = *std::find_if(reserved.begin(), reserved.end(), [&](const Utxo& x) { return x.txid == u.txid && x.vout == u.vout; });
    EXPECT_EQ(std::vector<UtxoRestriction>{UtxoRestriction::Locked}, r.restrictions);
    EXPECT_EQ(1000000u, m->balance(WPKH, {outpoint}).components.locked_sats);

    auto txs = m->transactions(WPKH);
    EXPECT_EQ(2u, txs.size());
    TransactionRecord t = record(*m, u.txid);
    EXPECT_EQ(TransactionStatus::Confirmed, t.status);
    EXPECT_EQ(1000000, t.net_change_sats);
    EXPECT_FALSE(t.replaced_by_txid.has_value());
    EXPECT_EQ(std::optional<std::uint64_t>(2000), m->fee_estimate("regtest", 6));
}

TEST(MemoryBackendTest, SimulationControls) {
    auto m = MemoryBackend::demo();
    std::string pending = m->receive(WPKH, 40000, 0);
    EXPECT_EQ(64u, pending.size());
    EXPECT_EQ(40000u, m->balance(WPKH, {}).components.pending_external_sats);
    EXPECT_EQ(TransactionStatus::Unconfirmed, record(*m, pending).status);

    std::string conflicting = m->receive_conflicting(WPKH, pending, 30000);
    m->replace("regtest", pending, conflicting);
    TransactionRecord replaced = record(*m, pending);
    EXPECT_EQ(TransactionStatus::Replaced, replaced.status);
    EXPECT_EQ(std::optional<std::string>(conflicting), replaced.replaced_by_txid);
    m->drop_pending("regtest", conflicting);
    EXPECT_EQ(TransactionStatus::Dropped, record(*m, conflicting).status);

    std::string next = m->receive(WPKH, 25000, 0);
    m->mine("regtest", 2);
    EXPECT_EQ(1002u, m->tip("regtest"));
    EXPECT_EQ(2u, record(*m, next).confirmations);
    m->reorg("regtest", 2);
    EXPECT_EQ(1000u, m->tip("regtest"));
    EXPECT_EQ(TransactionStatus::Unconfirmed, record(*m, next).status);

    m->receive_coinbase(PKH, 5000000, 10);
    EXPECT_EQ(5000000u, m->balance(PKH, {}).components.immature_sats);

    Utxo u = m->utxos(WPKH, {})[0];
    OutPoint outpoint{u.txid, u.vout};
    m->spend_by_user(WPKH, outpoint, u.value_sats - 1000);
    EXPECT_FALSE(m->is_unspent(WPKH, outpoint));

    m->set_wallet_state("w-regtest-main", WalletState::Locked);
    EXPECT_EQ(WalletState::Locked, m->wallet("w-regtest-main")->state);
    m->set_offline("regtest", true);
    EXPECT_EQ(SyncState::Offline, m->balance(WPKH, {}).sync.state);
    m->set_fee_estimate("regtest", std::nullopt);
    EXPECT_FALSE(m->fee_estimate("regtest", 6).has_value());

    std::string w = m->add_wallet("w-extra", "Extra", "regtest", WalletKind::Hardware);
    std::string a = m->add_account(w, "a-extra", "Extra account", ScriptType::P2wpkh, false);
    EXPECT_EQ(std::vector<std::string>{a}, m->wallet(w)->account_ids);
    EXPECT_FALSE(m->account(a)->can_sign);
}

TEST(MemoryBackendTest, InvalidArgumentsAndUnknownIdentifiers) {
    auto m = MemoryBackend::demo();
    EXPECT_THROW(m->add_wallet("w x", "Extra", "regtest", WalletKind::Software), std::invalid_argument);
    EXPECT_THROW(m->replace("regtest", "not a txid", std::string(64, 'a')), std::invalid_argument);
    EXPECT_THROW(m->receive("no-such-account", 1000, 0), std::runtime_error);
}

TEST(MemoryBackendTest, PsbtsMessagesAndBroadcast) {
    auto m = MemoryBackend::demo();
    TxOut pay{100000, m->utxos(PKH, {})[0].script_pub_key};
    CreatedPsbt created = m->create_psbt(WPKH, CreateRequest{{pay}, 2000, std::nullopt, true}, {});
    EXPECT_GT(created.fee, 0u);
    EXPECT_GT(created.vsize, 0u);
    EXPECT_EQ(1u, created.inputs.size());
    EXPECT_EQ(1u, created.change_output_indexes.size());

    SignedPsbt signed_psbt = m->sign_psbt(WPKH, created.psbt, {0});
    EXPECT_EQ(std::vector<std::uint32_t>{0}, signed_psbt.signed_inputs);
    EXPECT_NE(created.psbt.size(), signed_psbt.psbt.size());

    EXPECT_EQ(ErrorCode::PolicyViolation,
              pwc_error([&] { m->create_psbt(WPKH, CreateRequest{{pay}, 10, std::nullopt, true}, {}); }).code());

    Bytes script = m->utxos(WPKH, {})[0].script_pub_key;
    Bytes signature = m->sign_message(WPKH, script, "hello", MessageFormat::Bip322Simple);
    EXPECT_GT(signature.size(), 64u);
    EXPECT_EQ(ErrorCode::UnsupportedOperation,
              pwc_error([&] { m->sign_message(WPKH, script, "hello", MessageFormat::Bip322Full); }).code());

    Bytes unsigned_transaction = unsigned_tx(created.psbt);
    EXPECT_EQ(ErrorCode::TransactionRejected,
              pwc_error([&] { m->broadcast("regtest", unsigned_transaction); }).code());
    m->set_offline("regtest", true);
    EXPECT_EQ(ErrorCode::NetworkUnavailable, pwc_error([&] { m->broadcast("regtest", unsigned_transaction); }).code());
    EXPECT_THROW(m->sign_psbt(WPKH, Bytes{1, 2, 3}, {0}), std::invalid_argument);
}

}  // namespace
}  // namespace pwc::test
