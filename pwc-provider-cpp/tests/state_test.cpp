#include <gtest/gtest.h>

#include "support/harness.hpp"

namespace pwc::test {
namespace {

Bytes bytes(const std::string& s) { return Bytes(s.begin(), s.end()); }

TEST(StateTest, RestoredProviderKeepsCredentialsAndGrants) {
    auto h = Harness::start();
    Paired p = h->client({"wallets:read"});
    Bytes snapshot = h->provider.save_state();
    EXPECT_FALSE(snapshot.empty());
    auto prompts = std::make_shared<PromptQueue>();
    Config config = Config::defaults();
    config.provider_name = "Restored";
    auto restored = Provider::with_state(h->memory, config, PromptQueue::into(prompts), snapshot);
    EXPECT_EQ("Restored", restored.config().provider_name);

    auto before = h->provider.paired_clients();
    auto after = restored.paired_clients();
    ASSERT_EQ(before.size(), after.size());
    EXPECT_EQ(before[0].client_id, after[0].client_id);
    EXPECT_EQ(before[0].claimed_name, after[0].claimed_name);
    EXPECT_EQ(before[0].paired_at, after[0].paired_at);
    auto grants_before = h->provider.grants();
    auto grants_after = restored.grants();
    ASSERT_EQ(grants_before.size(), grants_after.size());
    EXPECT_EQ(grants_before[0].grant_id, grants_after[0].grant_id);
    EXPECT_EQ(grants_before[0].scopes, grants_after[0].scopes);
    EXPECT_EQ(grants_before[0].created_at, grants_after[0].created_at);

    auto again = Harness::serve(h->memory, std::move(restored), prompts);
    auto c = again->login(p.client_id, p.secret);
    EXPECT_EQ(2u, c->ok("wallet.list", json::object())["wallets"].size());
    EXPECT_EQ("Restored", c->ok("pwc.getCapabilities", json::object())["provider"]["name"]);
}

TEST(StateTest, CorruptOrUnknownSnapshotsAreRefused) {
    auto memory = MemoryBackend::demo();
    try {
        Provider::with_state(memory, Config::defaults(), reject_all, bytes("not json"));
        FAIL() << "a corrupt snapshot was accepted";
    } catch (const StateError& e) {
        EXPECT_EQ(StateError::Kind::Corrupt, e.kind());
    }
    try {
        Provider::with_state(memory, Config::defaults(), reject_all, bytes("{\"version\":99}"));
        FAIL() << "an unknown version was accepted";
    } catch (const StateError& e) {
        EXPECT_EQ(StateError::Kind::UnsupportedVersion, e.kind());
        EXPECT_STREQ("unsupported Provider state version 99", e.what());
    }
}

}  // namespace
}  // namespace pwc::test
