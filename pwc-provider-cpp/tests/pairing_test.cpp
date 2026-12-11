#include <gtest/gtest.h>

#include <thread>

#include "support/harness.hpp"
#include "support/sha256.hpp"

#ifdef _WIN32
#include <windows.h>
#else
#include <unistd.h>
#endif

namespace pwc::test {
namespace {

bool contains(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

int current_pid() {
#ifdef _WIN32
    return static_cast<int>(GetCurrentProcessId());
#else
    return static_cast<int>(::getpid());
#endif
}

TEST(PairingTest, ApprovedPairingPromptCarriesTheClaimsAndThePeer) {
    auto h = Harness::start();
    auto c = h->connect();
    c->hello();
    auto id = c->send_request(
        "local.pair", {{"client_name", "Example Trader"}, {"client_description", "Trades"}, {"pairing_code", "482913"}});
    auto p = h->next_prompt<PairingPrompt>();
    const PairingRequest& r = p->request();
    EXPECT_EQ(Prompt::Kind::Pairing, p->kind());
    EXPECT_EQ("Example Trader", r.claimed_name);
    EXPECT_EQ(std::optional<std::string>("Trades"), r.claimed_description);
    EXPECT_EQ("482913", r.pairing_code);
    EXPECT_EQ(std::optional<std::int32_t>(current_pid()), r.peer.pid);
    EXPECT_TRUE(r.peer.executable.has_value());
    EXPECT_TRUE(contains(p->text(), "Example Trader") && contains(p->text(), "unverified")) << p->text();
    EXPECT_TRUE(contains(p->text(), "482913") && contains(p->text(), std::to_string(current_pid()))) << p->text();
    EXPECT_FALSE(p->is_withdrawn());
    p->approve();
    EXPECT_THROW(p->approve(), std::logic_error);

    json result = c->response(id)["result"];
    std::string client_id = result["client_id"];
    EXPECT_EQ(0u, client_id.rfind("cl-", 0));
    EXPECT_EQ(client_id, c->ok("session.getInfo", json::object())["client_id"]);

    auto clients = h->provider.paired_clients();
    ASSERT_EQ(1u, clients.size());
    const PairedClient& pc = clients[0];
    EXPECT_EQ(client_id, pc.client_id);
    EXPECT_EQ("Example Trader", pc.claimed_name);
    EXPECT_EQ(std::optional<std::string>("Trades"), pc.claimed_description);
    EXPECT_EQ(r.peer.pid, pc.peer.pid);
    EXPECT_EQ(r.peer.executable, pc.peer.executable);
    EXPECT_FALSE(pc.remote.has_value());
    EXPECT_FALSE(pc.is_delegator);
    auto age = std::chrono::system_clock::now() - pc.paired_at;
    EXPECT_LT(std::chrono::abs(age), std::chrono::seconds(60));
    EXPECT_GE(pc.last_connected_at, pc.paired_at);

    h->login(client_id, from_hex(result["client_secret"].get<std::string>()));
}

TEST(PairingTest, RejectedPairing) {
    auto h = Harness::start();
    auto c = h->connect();
    c->hello();
    auto id = c->send_request("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}});
    auto p = h->next_prompt<PairingPrompt>();
    p->reject();
    EXPECT_THROW(p->reject(), std::logic_error);
    EXPECT_EQ("USER_REJECTED", LocalClient::code(c->response(id)));
    EXPECT_TRUE(h->provider.paired_clients().empty());
}

TEST(PairingTest, PromptWithdrawnWhenTheConnectionCloses) {
    auto h = Harness::start();
    auto c = h->connect();
    c->hello();
    c->send_request("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}});
    auto p = h->next_prompt<PairingPrompt>();
    c->close();
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (!p->is_withdrawn()) {
        ASSERT_LT(std::chrono::steady_clock::now(), deadline) << "prompt withdrawn";
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    p->approve();
    EXPECT_TRUE(h->provider.paired_clients().empty());
}

TEST(PairingTest, UnansweredPromptExpires) {
    Config config = Config::defaults();
    config.pairing_timeout = std::chrono::milliseconds(200);
    auto h = Harness::start(config);
    auto c = h->connect();
    c->hello();
    auto id = c->send_request("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}});
    auto p = h->next_prompt<PairingPrompt>();
    EXPECT_EQ("OPERATION_EXPIRED", LocalClient::code(c->response(id)));
    EXPECT_TRUE(p->is_withdrawn());
}

TEST(PairingTest, ThrowingHandlerRefusesThePrompt) {
    TempDir tmp;
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(),
                                     [](std::shared_ptr<Prompt>) { throw std::runtime_error("handler failed"); });
    auto server = start_server(provider, tmp);
    LocalClient c(server.path());
    c.hello();
    EXPECT_EQ("USER_REJECTED", c.fails("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}}));
}

TEST(PairingTest, ADroppedPromptIsRefused) {
    TempDir tmp;
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), [](std::shared_ptr<Prompt>) {});
    auto server = start_server(provider, tmp);
    LocalClient c(server.path());
    c.hello();
    EXPECT_EQ("USER_REJECTED", c.fails("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}}));
}

TEST(PairingTest, APromptMayBeAnsweredFromAnotherThread) {
    auto h = Harness::start();
    auto c = h->connect();
    c->hello();
    auto id = c->send_request("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}});
    auto p = h->next_prompt<PairingPrompt>();
    std::thread([p] { p->approve(); }).join();
    EXPECT_TRUE(c->response(id).contains("result"));
}

TEST(PairingTest, UnpairClosesTheConnectionsAndForgetsTheClient) {
    auto h = Harness::start();
    Paired p = h->pair();
    auto second = h->login(p.client_id, p.secret);
    h->provider.unpair_client(p.client_id);
    EXPECT_TRUE(p.client->closed());
    EXPECT_TRUE(second->closed());
    EXPECT_TRUE(h->provider.paired_clients().empty());
    auto again = h->connect();
    EXPECT_EQ("UNAUTHENTICATED", LocalClient::code(again->authenticate(again->hello(), p.client_id, p.secret)));
}

}  // namespace
}  // namespace pwc::test
