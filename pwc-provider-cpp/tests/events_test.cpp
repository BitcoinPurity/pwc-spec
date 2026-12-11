#include <gtest/gtest.h>

#include "support/harness.hpp"

namespace pwc::test {
namespace {

TEST(EventsTest, NotifyDeliversEventsToAuthorizedClients) {
    auto h = Harness::start();
    auto listener = h->client({"events:read", "wallets:read", "balances:read", "transactions:read"}).client;
    auto no_events = h->client({"balances:read"}).client;

    h->provider.notify(BalanceChanged{"a-regtest-wpkh"});
    json e = listener->next_event();
    EXPECT_EQ("account.balanceChanged", e["event_type"]);
    EXPECT_EQ("a-regtest-wpkh", e["account_id"]);
    no_events->no_event();

    std::string txid(64, 'a');
    h->provider.notify(TransactionChanged{"a-regtest-wpkh", txid, TransactionStatus::Confirmed});
    e = listener->next_event();
    EXPECT_EQ("account.transactionChanged", e["event_type"]);
    EXPECT_EQ(txid, e["payload"]["txid"]);
    EXPECT_EQ("confirmed", e["payload"]["status"]);

    h->provider.notify(WalletSyncChanged{"w-regtest-main"});
    e = listener->next_event();
    EXPECT_EQ("wallet.syncChanged", e["event_type"]);
    EXPECT_EQ("synced", e["payload"]["sync"]["state"]);

    h->memory->set_wallet_state("w-regtest-main", WalletState::Locked);
    h->provider.notify(WalletLocked{"w-regtest-main"});
    e = listener->next_event();
    EXPECT_EQ("wallet.locked", e["event_type"]);
    EXPECT_EQ("w-regtest-main", e["payload"]["wallet_id"]);
    h->provider.notify(BalanceChanged{"a-regtest-wpkh"});
    listener->no_event();

    h->memory->set_wallet_state("w-regtest-main", WalletState::Ready);
    h->provider.notify(WalletUnlocked{"w-regtest-main"});
    EXPECT_EQ("wallet.unlocked", listener->next_event()["event_type"]);

    h->provider.notify(BalanceChanged{"a-mainnet-wpkh"});
    listener->no_event();
}

TEST(EventsTest, InvalidEventsAreRefused) {
    auto h = Harness::start();
    EXPECT_THROW(h->provider.notify(BalanceChanged{"not an id"}), std::invalid_argument);
    EXPECT_THROW(h->provider.notify(TransactionChanged{"a-regtest-wpkh", "not a txid", TransactionStatus::Confirmed}),
                 std::invalid_argument);
}

}  // namespace
}  // namespace pwc::test
