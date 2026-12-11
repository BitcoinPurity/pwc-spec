#include <gtest/gtest.h>

#include "support/harness.hpp"

namespace pwc::test {
namespace {

using std::chrono::milliseconds;
using std::chrono::seconds;

TEST(ConfigTest, DefaultsAreThoseOfTheRustLibrary) {
    Config c = Config::defaults();
    EXPECT_EQ("PWC Provider", c.provider_name);
    EXPECT_EQ("0.1.0", c.provider_version);
    EXPECT_EQ(seconds(10), c.hello_timeout);
    EXPECT_EQ(seconds(60), c.auth_timeout);
    EXPECT_EQ(seconds(300), c.pairing_timeout);
    EXPECT_EQ(seconds(300), c.approval_timeout);
    EXPECT_EQ(seconds(600), c.reservation_ttl);
    for (const RateLimit& r : {c.pairing_limit, c.auth_failure_limit, c.prompt_limit}) {
        EXPECT_EQ(10u, r.max);
        EXPECT_EQ(seconds(60), r.window);
    }
    EXPECT_EQ(milliseconds(100), c.auth_failure_delay);
    EXPECT_EQ(1024u, c.event_buffer);
    EXPECT_FALSE(c.delegation);
    EXPECT_EQ(Limits::defaults().max_page_size, c.limits.max_page_size);
    EXPECT_EQ(Limits::defaults().high_fee_rate, c.limits.high_fee_rate);
}

TEST(ConfigTest, LimitDefaultsAreThoseOfTheApiContract) {
    Limits l = Limits::defaults();
    EXPECT_EQ(100u, l.max_page_size);
    EXPECT_EQ(100000u, l.max_psbt_bytes);
    EXPECT_EQ(5u, l.max_combine_psbts);
    EXPECT_EQ(400000u, l.max_raw_transaction_bytes);
    EXPECT_EQ(65536u, l.max_message_bytes);
    EXPECT_EQ(8u, l.max_concurrent_operations);
    EXPECT_EQ(86400u, l.operation_retention_seconds);
    EXPECT_EQ(500000u, l.high_fee_rate);
}

TEST(ConfigTest, TheProviderKeepsItsConfigAndAnnouncesIt) {
    Config config = Config::defaults();
    config.provider_name = "Host wallet";
    config.provider_version = "2.3.4";
    config.limits.max_page_size = 10;
    auto h = Harness::start(config);
    EXPECT_EQ("Host wallet", h->provider.config().provider_name);
    EXPECT_EQ(10u, h->provider.config().limits.max_page_size);
    auto p = h->pair();
    json caps = p.client->ok("pwc.getCapabilities", json::object());
    EXPECT_EQ("Host wallet", caps["provider"]["name"]);
    EXPECT_EQ("2.3.4", caps["provider"]["version"]);
    EXPECT_EQ(10, caps["limits"]["max_page_size"]);
}

TEST(ConfigTest, InvalidConfigsAreRefused) {
    auto memory = MemoryBackend::demo();
    Config empty_buffer = Config::defaults();
    empty_buffer.event_buffer = 0;
    EXPECT_THROW(Provider::create(memory, empty_buffer, reject_all), std::invalid_argument);
    Config negative = Config::defaults();
    negative.approval_timeout = milliseconds(-1);
    EXPECT_THROW(Provider::create(memory, negative, reject_all), std::invalid_argument);
    EXPECT_THROW(Provider::create(nullptr, Config::defaults(), reject_all), std::invalid_argument);
    EXPECT_THROW(Provider::create(memory, Config::defaults(), nullptr), std::invalid_argument);
}

TEST(ErrorCodeTest, WireNames) {
    EXPECT_EQ("INVALID_ARGUMENT", to_string(ErrorCode::InvalidArgument));
    EXPECT_EQ("UNSUPPORTED_PSBT_VERSION", to_string(ErrorCode::UnsupportedPsbtVersion));
    EXPECT_EQ("SYNC_INCOMPLETE", to_string(ErrorCode::SyncIncomplete));
    EXPECT_EQ("INTERNAL_ERROR", to_string(ErrorCode::InternalError));
    PwcError e(ErrorCode::WalletLocked, "Locked", std::string("{\"a\":1}"), true);
    EXPECT_EQ(ErrorCode::WalletLocked, e.code());
    EXPECT_STREQ("Locked", e.what());
    EXPECT_EQ("{\"a\":1}", e.details());
    EXPECT_EQ(std::optional<bool>(true), e.retryable());
}

}  // namespace
}  // namespace pwc::test
