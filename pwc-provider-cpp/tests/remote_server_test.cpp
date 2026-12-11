#include <gtest/gtest.h>

#include <future>
#include <regex>

#include "support/harness.hpp"
#include "support/peer.hpp"

namespace pwc::test {
namespace {

bool contains(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

template <class T>
std::shared_ptr<T> next(PromptQueue& prompts) {
    auto p = std::dynamic_pointer_cast<T>(prompts.poll(std::chrono::seconds(10)));
    if (!p) throw std::runtime_error("no prompt of the expected kind in time");
    return p;
}

template <class T>
T get(std::future<T>& f) {
    if (f.wait_for(std::chrono::seconds(20)) != std::future_status::ready) throw std::runtime_error("no result in time");
    return f.get();
}

RemoteError::Kind remote_error_of(std::future<PairedClient>& f) {
    try {
        get(f);
    } catch (const RemoteError& e) {
        return e.kind();
    }
    throw std::runtime_error("no RemoteError");
}

std::vector<std::string> ids(const std::vector<PairedClient>& clients) {
    std::vector<std::string> out;
    for (const auto& c : clients) out.push_back(c.client_id);
    return out;
}

// What the User of the tests grants: what was asked, on every regtest wallet.
GrantChoice as_requested(MemoryBackend& memory, const PermissionRequest& r) {
    std::vector<std::string> wallets;
    for (const auto& w : memory.wallets()) {
        if (w.network == "regtest") wallets.push_back(w.wallet_id);
    }
    return {"regtest", r.scopes, wallets, {}, r.expires_at, r.constraints};
}

TEST(RemoteServerTest, PairsShowsTheSasAndServesTheClientUntilItUnpairs) {
    Peer peer;
    auto prompts = std::make_shared<PromptQueue>();
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), PromptQueue::into(prompts));
    auto server = RemoteServer::start(provider, {peer.relay});
    auto pairing = std::async(std::launch::async, [&] { return server.pair(peer.uri); });
    auto prompt = next<RemotePairingPrompt>(*prompts);
    const RemotePairingRequest& r = prompt->request();
    EXPECT_EQ("Remote test client", r.claimed_name);
    EXPECT_EQ(std::vector<std::string>{peer.relay}, r.relays);
    EXPECT_TRUE(std::regex_match(r.sas, std::regex("[0-9]{6}"))) << r.sas;
    EXPECT_EQ(0u, peer.uri.rfind("pwc-remote://" + r.client_key + "?", 0)) << r.client_key;
    EXPECT_FALSE(r.delegator);
    EXPECT_TRUE(contains(prompt->text(), r.sas) && contains(prompt->text(), "unverified")) << prompt->text();
    prompt->approve();

    PairedClient client = get(pairing);
    EXPECT_EQ("Remote test client", client.claimed_name);
    ASSERT_TRUE(client.remote.has_value());
    EXPECT_EQ(r.client_key, client.remote->client_key);
    EXPECT_EQ(r.relays, client.remote->relays);
    EXPECT_FALSE(client.peer.pid.has_value());
    EXPECT_EQ(std::vector<std::string>{client.client_id}, ids(provider.paired_clients()));

    // The Client shows the same code, is answered, and then ends the pairing itself.
    EXPECT_EQ(r.sas, peer.next()["sas"]);
    EXPECT_EQ(client.client_id, peer.next()["session"]["client_id"]);
    EXPECT_EQ(true, peer.next()["done"]);
    EXPECT_TRUE(provider.paired_clients().empty());
}

TEST(RemoteServerTest, RefusedPairingIsReportedToTheClient) {
    Peer peer({"--expect-refusal"});
    auto prompts = std::make_shared<PromptQueue>();
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), PromptQueue::into(prompts));
    auto server = RemoteServer::start(provider, {peer.relay});
    auto pairing = std::async(std::launch::async, [&] { return server.pair(peer.uri); });
    next<RemotePairingPrompt>(*prompts)->reject();
    EXPECT_EQ(RemoteError::Kind::Refused, remote_error_of(pairing));
    EXPECT_EQ(true, peer.next()["rejected"]);
    EXPECT_TRUE(provider.paired_clients().empty());
}

TEST(RemoteServerTest, ADelegatorPairsThroughALoopbackRelayAndTheWalletManagesItsOrigins) {
    auto relay = LoopbackRelay::start(0);
    Peer peer({"--delegator", "--relay", relay.url()});
    auto prompts = std::make_shared<PromptQueue>();
    auto memory = MemoryBackend::demo();
    Config config = Config::defaults();
    config.delegation = true;
    auto provider = Provider::create(memory, config, PromptQueue::into(prompts));
    auto server = RemoteServer::start(provider, {relay.url()});
    auto pairing = std::async(std::launch::async, [&] { return server.pair(peer.uri); });
    auto prompt = next<RemotePairingPrompt>(*prompts);
    EXPECT_TRUE(prompt->request().delegator);
    EXPECT_TRUE(contains(prompt->text(), "on behalf of websites")) << prompt->text();
    prompt->approve();
    PairedClient delegator = get(pairing);
    EXPECT_TRUE(delegator.is_delegator);
    EXPECT_EQ(prompt->request().sas, peer.next()["sas"]);

    // The delegator asks for a permission on behalf of a website.
    std::string delegated = peer.next()["delegate"]["client_id"];
    auto permission = next<PermissionPrompt>(*prompts);
    const Requester& requester = permission->request().requester;
    EXPECT_EQ(delegated, requester.client_id);
    ASSERT_TRUE(requester.delegation.has_value());
    EXPECT_EQ("https://shop.example", requester.delegation->origin);
    EXPECT_FALSE(requester.delegation->is_private);
    EXPECT_EQ(delegator.client_id, requester.delegation->via_client_id);
    EXPECT_EQ("Remote test client", requester.delegation->via_name);
    EXPECT_TRUE(requester.remote.has_value());
    EXPECT_TRUE(contains(permission->text(), "https://shop.example")) << permission->text();
    permission->grant(as_requested(*memory, permission->request()));
    EXPECT_EQ("completed", peer.next()["operation"]["state"]);
    EXPECT_EQ(true, peer.next()["done"]);

    // The wallet lists the origin, revokes it, and keeps the delegator.
    auto principals = provider.delegated_principals(delegator.client_id);
    ASSERT_EQ(1u, principals.size());
    EXPECT_EQ(delegated, principals[0].client_id);
    EXPECT_EQ("https://shop.example", principals[0].origin);
    EXPECT_FALSE(principals[0].is_private);
    EXPECT_TRUE(provider.delegated_principals(delegated).empty());
    EXPECT_EQ(std::vector<std::string>{delegator.client_id}, ids(provider.paired_clients()));
    auto has_grant = [&] {
        auto grants = provider.grants();
        return std::any_of(grants.begin(), grants.end(), [&](const Grant& g) { return g.client_id == delegated; });
    };
    EXPECT_TRUE(has_grant());
    EXPECT_TRUE(provider.revoke_delegated(delegated));
    EXPECT_TRUE(provider.delegated_principals(delegator.client_id).empty());
    EXPECT_FALSE(has_grant());
    EXPECT_FALSE(provider.revoke_delegated(delegated));
    EXPECT_FALSE(provider.revoke_delegated(delegator.client_id));
    EXPECT_TRUE(provider.paired_clients()[0].is_delegator);
}

TEST(RemoteServerTest, ADelegatorIsRefusedWithoutAPromptWhenDelegationIsOff) {
    auto relay = LoopbackRelay::start(0);
    Peer peer({"--delegator", "--expect-refusal", "--relay", relay.url()});
    auto prompts = std::make_shared<PromptQueue>();
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), PromptQueue::into(prompts));
    auto server = RemoteServer::start(provider, {relay.url()});
    try {
        server.pair(peer.uri);
        FAIL() << "a delegator was paired";
    } catch (const RemoteError& e) {
        EXPECT_EQ(RemoteError::Kind::DelegationDisabled, e.kind());
    }
    EXPECT_EQ(true, peer.next()["rejected"]);
    EXPECT_FALSE(prompts->poll(std::chrono::milliseconds(0)));
    EXPECT_TRUE(provider.paired_clients().empty());
}

TEST(RemoteServerTest, AnOrdinaryPairingIsNotADelegator) {
    auto relay = LoopbackRelay::start(0);
    Peer peer({"--relay", relay.url()});
    auto prompts = std::make_shared<PromptQueue>();
    auto memory = MemoryBackend::demo();
    Config config = Config::defaults();
    config.delegation = true;
    auto provider = Provider::create(memory, config, PromptQueue::into(prompts));
    auto server = RemoteServer::start(provider, {relay.url()});
    auto pairing = std::async(std::launch::async, [&] { return server.pair(peer.uri); });
    auto prompt = next<RemotePairingPrompt>(*prompts);
    EXPECT_FALSE(prompt->request().delegator);
    prompt->approve();
    PairedClient client = get(pairing);
    EXPECT_FALSE(client.is_delegator);
    EXPECT_TRUE(provider.delegated_principals(client.client_id).empty());
    EXPECT_TRUE(peer.next().contains("sas"));
}

TEST(RemoteServerTest, InvalidRelaysAndUrisAreRefused) {
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), reject_all);
    auto kind_of = [&](const std::vector<std::string>& relays) {
        try {
            RemoteServer::start(provider, relays);
        } catch (const RemoteError& e) {
            return e.kind();
        }
        throw std::runtime_error("relays accepted");
    };
    EXPECT_EQ(RemoteError::Kind::InvalidRelay, kind_of({"http://relay.example"}));
    EXPECT_EQ(RemoteError::Kind::InvalidRelay, kind_of({"ws://relay.example"}));
    auto server = RemoteServer::start(provider, {"wss://relay.example"});
    try {
        server.pair("pwc-remote://nobody");
        FAIL() << "an invalid URI was accepted";
    } catch (const RemoteError& e) {
        EXPECT_EQ(RemoteError::Kind::InvalidUri, e.kind());
    }
    server.close();
    server.close();
    try {
        server.pair("pwc-remote://nobody");
        FAIL() << "a closed server paired";
    } catch (const RemoteError& e) {
        EXPECT_EQ(RemoteError::Kind::Closed, e.kind());
    }
}

TEST(RemoteServerTest, CloseEndsAPairingThatWaitsForTheUser) {
    std::string uri =
        "pwc-remote://79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
        "?v=1&secret=000102030405060708090a0b0c0d0e0f&relay=wss%3A%2F%2Frelay.example&name=App";
    auto prompts = std::make_shared<PromptQueue>();
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), PromptQueue::into(prompts));
    auto server = RemoteServer::start(provider, {"wss://relay.example"});
    auto pairing = std::async(std::launch::async, [&] { return server.pair(uri); });
    auto prompt = next<RemotePairingPrompt>(*prompts);
    EXPECT_EQ(std::vector<std::string>{"wss://relay.example"}, prompt->request().relays);
    server.close();
    EXPECT_EQ(RemoteError::Kind::Closed, remote_error_of(pairing));
    EXPECT_TRUE(prompt->is_withdrawn());
    EXPECT_TRUE(provider.paired_clients().empty());
}

}  // namespace
}  // namespace pwc::test
