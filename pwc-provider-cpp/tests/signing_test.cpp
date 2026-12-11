#include <gtest/gtest.h>

#include <algorithm>

#include "support/forwarding_backend.hpp"
#include "support/harness.hpp"

namespace pwc::test {
namespace {

const std::string WPKH = "a-regtest-wpkh";
const std::vector<std::string> SCOPES = {"balances:read", "utxos:read",           "transactions:read", "psbt:create",
                                         "psbt:sign",     "transactions:broadcast", "messages:sign"};

Bytes base64_decode(const std::string& s) {
    static const std::string chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    Bytes out;
    std::uint32_t acc = 0;
    int bits = 0;
    for (char ch : s) {
        if (ch == '=') break;
        acc = acc << 6 | static_cast<std::uint32_t>(chars.find(ch));
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out.push_back(static_cast<std::uint8_t>(acc >> bits));
        }
    }
    return out;
}

bool contains(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

class SigningTest : public ::testing::TestWithParam<std::string> {
protected:
    std::unique_ptr<Harness> start() {
        if (GetParam() == "memory") return Harness::start();
        return Harness::start(Config::defaults(), [this](const std::shared_ptr<MemoryBackend>& m) {
            return cpp = std::make_shared<ForwardingBackend>(m);
        });
    }
    std::shared_ptr<ForwardingBackend> cpp;
};

TEST_P(SigningTest, ApprovedPaymentIsFinalizedAndBroadcast) {
    auto h = start();
    auto c = h->client(SCOPES).client;
    std::string to = h->memory->receive_address("a-regtest-watch").address;
    json created = c->ok("psbt.create", {{"account_id", WPKH},
                                         {"outputs", {{{"address", to}, {"amount_sats", "300000"}}}},
                                         {"fee_policy", {{"type", "wallet_estimate"}, {"target_blocks", 6}}},
                                         {"idempotency_key", "c"}})["result"];
    json op = c->ok("psbt.sign", {{"account_id", WPKH}, {"psbt", created["psbt"]}, {"idempotency_key", "s"}});
    EXPECT_EQ("awaiting_approval", op["state"]);

    auto prompt = h->next_prompt<PsbtSignPrompt>();
    const PsbtSignRequest& r = prompt->request();
    EXPECT_EQ(WPKH, r.account_id);
    EXPECT_EQ("regtest", r.network);
    EXPECT_EQ(std::vector<std::uint32_t>{0}, r.inputs_to_sign);
    EXPECT_EQ(1u, r.input_count);
    EXPECT_EQ(std::stoull(created["fee_sats"].get<std::string>()), r.fee_sats);
    EXPECT_EQ(2000u, r.fee_rate_sat_per_kvb);
    EXPECT_EQ(base64_decode(created["psbt"]), r.psbt);
    auto payment = std::find_if(r.outputs.begin(), r.outputs.end(), [](const OutputSummary& o) { return !o.to_this_account; });
    ASSERT_NE(r.outputs.end(), payment);
    EXPECT_EQ(std::optional<std::string>(to), payment->address);
    EXPECT_EQ(300000u, payment->amount_sats);
    EXPECT_EQ(0u, payment->script_pub_key.rfind("0014", 0));
    EXPECT_TRUE(std::any_of(r.outputs.begin(), r.outputs.end(), [](const OutputSummary& o) { return o.to_this_account; }))
        << "change";
    EXPECT_TRUE(contains(prompt->text(), "pay 300000 sat to " + to)) << prompt->text();
    prompt->approve();

    json done = c->wait_for(op["operation_id"].get<std::string>());
    ASSERT_EQ("completed", done["state"]) << done.dump();
    EXPECT_EQ("complete", done["result"]["signing_status"]);
    json fin = c->ok("psbt.finalize", {{"psbt", done["result"]["psbt"]}});
    EXPECT_EQ(true, fin["complete"]);
    json sent = c->ok("transaction.broadcast",
                      {{"account_id", WPKH}, {"raw_transaction", fin["raw_transaction"]}, {"idempotency_key", "b"}});
    EXPECT_EQ("completed", sent["state"]) << sent.dump();
    std::string txid = fin["txid"];
    EXPECT_EQ(txid, sent["result"]["txid"]);
    EXPECT_EQ("unconfirmed",
              c->ok("transaction.get", {{"account_id", WPKH}, {"txid", txid}})["transaction"]["status"]);

    std::string address = c->ok("utxo.list", {{"account_id", WPKH}})["utxos"][0]["address"];
    std::string message = "Zahlung an Caf\xc3\xa9 \xe2\x80\x93 \xe6\x94\xaf\xe4\xbb\x98 \xe2\x9c\x93  \n\t ";
    json sign = c->ok("message.sign", {{"account_id", WPKH},
                                       {"address", address},
                                       {"message", message},
                                       {"format", "bip322-simple"},
                                       {"idempotency_key", "m"}});
    auto mp = h->next_prompt<MessageSignPrompt>();
    EXPECT_EQ(WPKH, mp->request().account_id);
    EXPECT_EQ("regtest", mp->request().network);
    EXPECT_EQ(address, mp->request().address);
    EXPECT_EQ(message, mp->request().message);
    EXPECT_EQ(MessageFormat::Bip322Simple, mp->request().format);
    mp->approve();
    json signed_message = c->wait_for(sign["operation_id"].get<std::string>());
    json valid = c->ok("message.verify", {{"network", "regtest"},
                                          {"address", address},
                                          {"message", message},
                                          {"signature", signed_message["result"]["signature"]},
                                          {"format", "bip322-simple"}});
    EXPECT_EQ(true, valid["valid"]);

    if (cpp) {
        auto called = cpp->called();
        for (const char* m : {"fee_estimate", "create_psbt", "owns_script", "is_unspent", "owned_output", "sign_psbt",
                              "broadcast", "sign_message"}) {
            EXPECT_EQ(1u, called.count(m)) << m;
        }
    }
}

TEST_P(SigningTest, RejectedSignatures) {
    auto h = start();
    auto c = h->client(SCOPES).client;
    std::string to = h->memory->receive_address("a-regtest-watch").address;
    json created = c->ok("psbt.create", {{"account_id", WPKH},
                                         {"outputs", {{{"address", to}, {"amount_sats", "1000"}}}},
                                         {"fee_policy", {{"type", "rate"}, {"sat_per_kvb", "1000"}}},
                                         {"idempotency_key", "c"}})["result"];
    json op = c->ok("psbt.sign", {{"account_id", WPKH}, {"psbt", created["psbt"]}, {"idempotency_key", "s"}});
    h->next_prompt<PsbtSignPrompt>()->reject();
    EXPECT_EQ("rejected", c->wait_for(op["operation_id"].get<std::string>())["state"]);

    std::string address = c->ok("utxo.list", {{"account_id", WPKH}})["utxos"][0]["address"];
    json sign = c->ok("message.sign", {{"account_id", WPKH},
                                       {"address", address},
                                       {"message", "m"},
                                       {"format", "bip322-simple"},
                                       {"idempotency_key", "m"}});
    auto mp = h->next_prompt<MessageSignPrompt>();
    EXPECT_FALSE(mp->is_withdrawn());
    mp->reject();
    EXPECT_EQ("rejected", c->wait_for(sign["operation_id"].get<std::string>())["state"]);
}

INSTANTIATE_TEST_SUITE_P(Backends, SigningTest, ::testing::Values("memory", "cpp"),
                         [](const auto& info) { return info.param; });

}  // namespace
}  // namespace pwc::test
