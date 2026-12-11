#include <gtest/gtest.h>

#include "support/harness.hpp"

namespace pwc::test {
namespace {

bool contains(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

// The RFC 3339 form the Provider accepts, in UTC with milliseconds.
std::string rfc3339(Timestamp t) {
    auto ms = t.time_since_epoch().count();
    std::time_t secs = static_cast<std::time_t>(ms / 1000);
    std::tm tm{};
#ifdef _WIN32
    gmtime_s(&tm, &secs);
#else
    gmtime_r(&secs, &tm);
#endif
    char buf[32];
    std::strftime(buf, sizeof(buf), "%Y-%m-%dT%H:%M:%S", &tm);
    char out[40];
    std::snprintf(out, sizeof(out), "%s.%03dZ", buf, static_cast<int>(ms % 1000));
    return out;
}

TEST(PermissionsTest, PermissionPromptCarriesTheRequestAndGrantCreatesAGrant) {
    auto h = Harness::start();
    Paired p = h->pair();
    auto until = std::chrono::time_point_cast<std::chrono::milliseconds>(std::chrono::system_clock::now()) +
                 std::chrono::hours(24);
    json op = p.client->ok("session.requestPermissions",
                           {{"scopes", {"wallets:read", "balances:read"}},
                            {"network", "regtest"},
                            {"wallet_ids", {"w-regtest-main", "no-such-wallet"}},
                            {"expires_at", rfc3339(until)},
                            {"constraints", {{"max_amount_sats_per_request", "50000"}}},
                            {"idempotency_key", "k-1"}});
    auto prompt = h->next_prompt<PermissionPrompt>();
    const PermissionRequest& r = prompt->request();
    EXPECT_EQ(p.client_id, r.requester.client_id);
    EXPECT_EQ("Test client", r.requester.claimed_name);
    EXPECT_FALSE(r.requester.remote.has_value());
    EXPECT_FALSE(r.requester.delegation.has_value());
    EXPECT_EQ((std::vector<std::string>{"wallets:read", "balances:read"}), r.scopes);
    EXPECT_EQ(std::optional<std::string>("regtest"), r.network);
    EXPECT_EQ(std::vector<std::string>{"w-regtest-main"}, r.wallet_ids) << "unknown wallets removed";
    EXPECT_TRUE(r.account_ids.empty());
    EXPECT_EQ(std::optional<Timestamp>(until), r.expires_at);
    ASSERT_TRUE(r.constraints.has_value());
    EXPECT_EQ(std::optional<std::uint64_t>(50000), r.constraints->max_amount_sats_per_request);
    EXPECT_FALSE(r.constraints->valid_until.has_value());
    EXPECT_TRUE(contains(prompt->text(), "Permission request from")) << prompt->text();
    prompt->grant(h->as_requested(r));
    EXPECT_THROW(prompt->grant(h->as_requested(r)), std::logic_error);

    json done = p.client->wait_for(op["operation_id"].get<std::string>());
    EXPECT_EQ("completed", done["state"]);
    auto grants = h->provider.grants();
    ASSERT_EQ(1u, grants.size());
    const Grant& g = grants[0];
    EXPECT_EQ(p.client_id, g.client_id);
    EXPECT_EQ("regtest", g.network);
    EXPECT_EQ((std::vector<std::string>{"wallets:read", "balances:read"}), g.scopes);
    EXPECT_EQ(std::vector<std::string>{"w-regtest-main"}, g.wallet_ids);
    EXPECT_EQ(std::optional<Timestamp>(until), g.expires_at);
    EXPECT_EQ(GrantStatus::Active, g.status);
    ASSERT_TRUE(g.constraints.has_value());
    EXPECT_EQ(std::optional<std::uint64_t>(50000), g.constraints->max_amount_sats_per_request);
    EXPECT_LT(g.created_at, std::chrono::system_clock::now() + std::chrono::seconds(1));

    json wallets = p.client->ok("wallet.list", json::object())["wallets"];
    ASSERT_EQ(1u, wallets.size());
    EXPECT_EQ("w-regtest-main", wallets[0]["wallet_id"]);

    EXPECT_TRUE(h->provider.revoke_grant(g.grant_id));
    EXPECT_FALSE(h->provider.revoke_grant("no-such-grant"));
    EXPECT_EQ(GrantStatus::Revoked, h->provider.grants()[0].status);
    EXPECT_EQ("PERMISSION_REVOKED", p.client->fails("wallet.list", json::object()));
}

TEST(PermissionsTest, RejectedPermissionRequest) {
    auto h = Harness::start();
    Paired p = h->pair();
    json op = p.client->ok("session.requestPermissions", {{"scopes", {"wallets:read"}}, {"idempotency_key", "k-1"}});
    auto prompt = h->next_prompt<PermissionPrompt>();
    EXPECT_FALSE(prompt->request().network.has_value());
    EXPECT_FALSE(prompt->request().expires_at.has_value());
    EXPECT_FALSE(prompt->request().constraints.has_value());
    prompt->reject();
    EXPECT_EQ("rejected", p.client->wait_for(op["operation_id"].get<std::string>())["state"]);
    EXPECT_TRUE(h->provider.grants().empty());
}

TEST(PermissionsTest, GrantChoiceIsValidated) {
    auto h = Harness::start();
    Paired p = h->pair();
    p.client->ok("session.requestPermissions", {{"scopes", {"wallets:read"}}, {"idempotency_key", "k-1"}});
    auto prompt = h->next_prompt<PermissionPrompt>();
    GrantChoice bad{"Not A Network", {"wallets:read"}, {}, {}, std::nullopt, std::nullopt};
    EXPECT_THROW(prompt->grant(bad), std::invalid_argument);
    GrantChoice bad_scope{"regtest", {"no:such-scope"}, {}, {}, std::nullopt, std::nullopt};
    EXPECT_THROW(prompt->grant(bad_scope), std::invalid_argument);
    prompt->grant(h->as_requested(prompt->request()));
}

}  // namespace
}  // namespace pwc::test
