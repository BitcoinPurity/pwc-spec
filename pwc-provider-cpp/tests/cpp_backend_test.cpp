#include <gtest/gtest.h>

#include <future>

#include "support/forwarding_backend.hpp"
#include "support/harness.hpp"

namespace pwc::test {
namespace {

const std::string WPKH = "a-regtest-wpkh";
const std::vector<std::string> READ_SCOPES = {"wallets:read",      "balances:read",     "addresses:read",
                                              "addresses:create", "transactions:read", "utxos:read"};

void drop_times(json& n) {
    if (n.is_object()) {
        for (auto it = n.begin(); it != n.end();) {
            const std::string& key = it.key();
            if (key.size() >= 3 && key.compare(key.size() - 3, 3, "_at") == 0) {
                it = n.erase(it);
            } else {
                drop_times(*it);
                ++it;
            }
        }
    } else if (n.is_array()) {
        for (auto& e : n) drop_times(e);
    }
}

// Every read method, with timestamps removed from the answers.
std::vector<json> read_everything(Harness& h) {
    auto c = h.client(READ_SCOPES).client;
    std::vector<json> out;
    out.push_back(c->ok("wallet.list", json::object()));
    out.push_back(c->ok("account.list", {{"wallet_id", "w-regtest-main"}}));
    out.push_back(c->ok("account.getBalance", {{"account_id", WPKH}}));
    out.push_back(c->ok("address.getReceiveAddress", {{"account_id", WPKH}}));
    out.push_back(c->ok("address.create", {{"account_id", WPKH}, {"label", "Invoice 7"}, {"idempotency_key", "a-1"}}));
    out.push_back(c->ok("address.list", {{"account_id", WPKH}}));
    json utxos = c->ok("utxo.list", {{"account_id", WPKH}});
    out.push_back(utxos);
    out.push_back(c->ok("transaction.list", {{"account_id", WPKH}}));
    std::string txid = utxos["utxos"][0]["txid"];
    out.push_back(c->ok("transaction.get", {{"account_id", WPKH}, {"txid", txid}}));
    for (auto& j : out) drop_times(j);
    return out;
}

struct Forwarding {
    std::shared_ptr<ForwardingBackend> backend;
    BackendFactory factory() {
        return [this](const std::shared_ptr<MemoryBackend>& m) { return backend = std::make_shared<ForwardingBackend>(m); };
    }
};

TEST(CppBackendTest, ReadMethodsAnswerAsWithTheInMemoryBackend) {
    std::vector<json> direct;
    {
        auto h = Harness::start();
        direct = read_everything(*h);
    }
    Forwarding f;
    {
        auto h = Harness::start(Config::defaults(), f.factory());
        EXPECT_EQ(direct, read_everything(*h));
    }
    auto called = f.backend->called();
    for (const char* m : {"wallets", "account", "balance", "receive_address", "create_address", "addresses", "utxos",
                          "transactions"}) {
        EXPECT_EQ(1u, called.count(m)) << m;
    }
}

TEST(CppBackendTest, PwcErrorBecomesTheRequestsError) {
    Forwarding f;
    auto h = Harness::start(Config::defaults(), f.factory());
    auto c = h->client(READ_SCOPES).client;
    f.backend->fail("balance", std::make_exception_ptr(PwcError(ErrorCode::SyncIncomplete, "Still syncing",
                                                                std::string("{\"progress\":0.5}"), true)));
    json e = c->call("account.getBalance", {{"account_id", WPKH}})["error"]["data"];
    EXPECT_EQ("SYNC_INCOMPLETE", e["code"]);
    EXPECT_EQ("Still syncing", e["message"]);
    EXPECT_EQ(0.5, e["details"]["progress"]);
    EXPECT_EQ(true, e["retryable"]);
}

TEST(CppBackendTest, NotifyFromInsideABackendMethod) {
    Forwarding f;
    auto h = Harness::start(Config::defaults(), f.factory());
    auto c = h->client({"balances:read", "events:read"}).client;
    const Provider& provider = h->provider;
    f.backend->on_balance([&provider] { provider.notify(BalanceChanged{WPKH}); });
    auto done = std::async(std::launch::async, [&] {
        c->ok("account.getBalance", {{"account_id", WPKH}});
        return c->next_event()["event_type"].get<std::string>();
    });
    ASSERT_EQ(std::future_status::ready, done.wait_for(std::chrono::seconds(10)));
    EXPECT_EQ("account.balanceChanged", done.get());
}

TEST(CppBackendTest, OtherExceptionsGiveInternalError) {
    Forwarding f;
    auto h = Harness::start(Config::defaults(), f.factory());
    auto c = h->client(READ_SCOPES).client;
    f.backend->fail("utxos", std::make_exception_ptr(std::logic_error("backend bug")));
    EXPECT_EQ("INTERNAL_ERROR", c->fails("utxo.list", {{"account_id", WPKH}}));
    f.backend->fail("utxos", std::make_exception_ptr(42));
    EXPECT_EQ("INTERNAL_ERROR", c->fails("utxo.list", {{"account_id", WPKH}}));
    f.backend->clear_failures();
    c->ok("utxo.list", {{"account_id", WPKH}});
}

TEST(CppBackendTest, FailingInventoryReadsAsEmpty) {
    Forwarding f;
    auto h = Harness::start(Config::defaults(), f.factory());
    auto c = h->client(READ_SCOPES).client;
    f.backend->fail("wallets", std::make_exception_ptr(std::logic_error("backend bug")));
    EXPECT_EQ(0u, c->ok("wallet.list", json::object())["wallets"].size());
}

// A backend whose records the library refuses: an invalid network and an invalid txid.
class InvalidBackend final : public WalletBackend {
public:
    explicit InvalidBackend(std::shared_ptr<MemoryBackend> m) : memory_(std::move(m)) {}
    std::vector<WalletInfo> wallets() override {
        auto w = memory_->wallets();
        w[0].network = "Not A Network";
        return w;
    }
    std::optional<AccountInfo> account(const std::string& id) override { return memory_->account(id); }
    Balance balance(const std::string& id, const std::set<OutPoint>& r) override { return memory_->balance(id, r); }
    AddressRecord receive_address(const std::string& id) override { return memory_->receive_address(id); }
    AddressRecord create_address(const std::string& id, const std::optional<std::string>& l) override {
        return memory_->create_address(id, l);
    }
    std::vector<AddressRecord> addresses(const std::string& id) override { return memory_->addresses(id); }
    std::vector<Utxo> utxos(const std::string& id, const std::set<OutPoint>& r) override {
        auto u = memory_->utxos(id, r);
        u[0].txid = "not a txid";
        return u;
    }
    std::vector<TransactionRecord> transactions(const std::string& id) override { return memory_->transactions(id); }
    bool owns_script(const std::string& id, const Bytes& s) override { return memory_->owns_script(id, s); }
    bool is_unspent(const std::string& id, const OutPoint& o) override { return memory_->is_unspent(id, o); }
    std::optional<std::uint64_t> fee_estimate(const std::string& n, std::uint64_t t) override {
        return memory_->fee_estimate(n, t);
    }
    CreatedPsbt create_psbt(const std::string& id, const CreateRequest& r, const std::set<OutPoint>& e) override {
        return memory_->create_psbt(id, r, e);
    }
    std::optional<TxOut> owned_output(const std::string& id, const OutPoint& o) override {
        return memory_->owned_output(id, o);
    }
    SignedPsbt sign_psbt(const std::string& id, const Bytes& p, const std::vector<std::uint32_t>& i) override {
        return memory_->sign_psbt(id, p, i);
    }
    Bytes sign_message(const std::string& id, const Bytes& s, const std::string& m, MessageFormat f) override {
        return memory_->sign_message(id, s, m, f);
    }
    std::string broadcast(const std::string& n, const Bytes& t) override { return memory_->broadcast(n, t); }

private:
    std::shared_ptr<MemoryBackend> memory_;
};

TEST(CppBackendTest, InvalidRecordsCountAsNoResult) {
    auto h = Harness::start(Config::defaults(), [](const std::shared_ptr<MemoryBackend>& m) {
        return std::make_shared<InvalidBackend>(m);
    });
    auto c = h->client(READ_SCOPES).client;
    EXPECT_EQ(0u, c->ok("wallet.list", json::object())["wallets"].size());
    EXPECT_EQ("INTERNAL_ERROR", c->fails("utxo.list", {{"account_id", WPKH}}));
}

TEST(CppBackendTest, TheBackendIsReleasedWithTheProvider) {
    std::weak_ptr<ForwardingBackend> weak;
    {
        Forwarding f;
        auto h = Harness::start(Config::defaults(), f.factory());
        weak = f.backend;
    }
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (!weak.expired()) {
        ASSERT_LT(std::chrono::steady_clock::now(), deadline) << "backend released";
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
}

}  // namespace
}  // namespace pwc::test
