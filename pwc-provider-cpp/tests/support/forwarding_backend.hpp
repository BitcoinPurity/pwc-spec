// A C++ backend that forwards to the in-memory one, records each method called and can be made to fail.
#pragma once

#include <exception>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>

#include "pwc/provider.hpp"

namespace pwc::test {

using namespace pwc::provider;

class ForwardingBackend final : public WalletBackend {
public:
    explicit ForwardingBackend(std::shared_ptr<MemoryBackend> memory) : memory_(std::move(memory)) {}

    std::set<std::string> called() {
        std::lock_guard<std::mutex> lock(mutex_);
        return called_;
    }
    // A method's name mapped to the exception it throws.
    void fail(const std::string& method, std::exception_ptr e) {
        std::lock_guard<std::mutex> lock(mutex_);
        failures_[method] = std::move(e);
    }
    void clear_failures() {
        std::lock_guard<std::mutex> lock(mutex_);
        failures_.clear();
    }
    // Runs inside balance, before it answers.
    void on_balance(std::function<void()> f) {
        std::lock_guard<std::mutex> lock(mutex_);
        on_balance_ = std::move(f);
    }

    std::vector<WalletInfo> wallets() override {
        enter("wallets");
        return memory_->wallets();
    }
    std::optional<AccountInfo> account(const std::string& id) override {
        enter("account");
        return memory_->account(id);
    }
    Balance balance(const std::string& id, const std::set<OutPoint>& reserved) override {
        enter("balance");
        std::function<void()> hook;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            hook = on_balance_;
        }
        if (hook) hook();
        return memory_->balance(id, reserved);
    }
    AddressRecord receive_address(const std::string& id) override {
        enter("receive_address");
        return memory_->receive_address(id);
    }
    AddressRecord create_address(const std::string& id, const std::optional<std::string>& label) override {
        enter("create_address");
        return memory_->create_address(id, label);
    }
    std::vector<AddressRecord> addresses(const std::string& id) override {
        enter("addresses");
        return memory_->addresses(id);
    }
    std::vector<Utxo> utxos(const std::string& id, const std::set<OutPoint>& reserved) override {
        enter("utxos");
        return memory_->utxos(id, reserved);
    }
    std::vector<TransactionRecord> transactions(const std::string& id) override {
        enter("transactions");
        return memory_->transactions(id);
    }
    bool owns_script(const std::string& id, const Bytes& script) override {
        enter("owns_script");
        return memory_->owns_script(id, script);
    }
    bool is_unspent(const std::string& id, const OutPoint& outpoint) override {
        enter("is_unspent");
        return memory_->is_unspent(id, outpoint);
    }
    std::optional<std::uint64_t> fee_estimate(const std::string& network, std::uint64_t target) override {
        enter("fee_estimate");
        return memory_->fee_estimate(network, target);
    }
    CreatedPsbt create_psbt(const std::string& id, const CreateRequest& request,
                            const std::set<OutPoint>& excluded) override {
        enter("create_psbt");
        return memory_->create_psbt(id, request, excluded);
    }
    std::optional<TxOut> owned_output(const std::string& id, const OutPoint& outpoint) override {
        enter("owned_output");
        return memory_->owned_output(id, outpoint);
    }
    SignedPsbt sign_psbt(const std::string& id, const Bytes& psbt, const std::vector<std::uint32_t>& inputs) override {
        enter("sign_psbt");
        return memory_->sign_psbt(id, psbt, inputs);
    }
    Bytes sign_message(const std::string& id, const Bytes& script, const std::string& message,
                       MessageFormat format) override {
        enter("sign_message");
        return memory_->sign_message(id, script, message, format);
    }
    std::string broadcast(const std::string& network, const Bytes& tx) override {
        enter("broadcast");
        return memory_->broadcast(network, tx);
    }

private:
    void enter(const std::string& method) {
        std::exception_ptr e;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            called_.insert(method);
            auto it = failures_.find(method);
            if (it != failures_.end()) e = it->second;
        }
        if (e) std::rethrow_exception(e);
    }

    std::shared_ptr<MemoryBackend> memory_;
    std::mutex mutex_;
    std::set<std::string> called_;
    std::map<std::string, std::exception_ptr> failures_;
    std::function<void()> on_balance_;
};

}  // namespace pwc::test
