// A Provider on the in-memory wallet, served on a temporary endpoint; prompts are queued for the test.
#pragma once

#include <chrono>
#include <condition_variable>
#include <deque>
#include <filesystem>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include <gtest/gtest.h>

#include "pwc/provider.hpp"
#include "support/local_client.hpp"

namespace pwc::test {

using namespace pwc::provider;

#ifdef _WIN32
inline constexpr bool WINDOWS = true;
#else
inline constexpr bool WINDOWS = false;
#endif

// A new empty directory, removed with its contents when destroyed.
class TempDir {
public:
    TempDir();
    ~TempDir();
    TempDir(const TempDir&) = delete;
    TempDir& operator=(const TempDir&) = delete;
    const std::filesystem::path& path() const { return path_; }
    std::string operator/(const std::string& name) const { return (path_ / name).string(); }

private:
    std::filesystem::path path_;
};

std::string random_suffix();

class PromptQueue {
public:
    void push(std::shared_ptr<Prompt> prompt);
    std::shared_ptr<Prompt> poll(std::chrono::milliseconds timeout);
    // A handler that queues every prompt here.
    static PromptHandler into(const std::shared_ptr<PromptQueue>& queue);

private:
    std::mutex mutex_;
    std::condition_variable cv_;
    std::deque<std::shared_ptr<Prompt>> prompts_;
};

// Serves on a temporary directory on macOS and Linux; on Windows, whose pipe namespace every test shares, on a
// pipe with its own provider id.
LocalServer start_server(const Provider& provider, const TempDir& tmp);

void reject_all(std::shared_ptr<Prompt> prompt);

struct Paired {
    std::unique_ptr<LocalClient> client;
    std::string client_id;
    Bytes secret;
};

using BackendFactory = std::function<std::shared_ptr<WalletBackend>(const std::shared_ptr<MemoryBackend>&)>;

class Harness {
public:
    static std::unique_ptr<Harness> start(Config config = Config::defaults(), const BackendFactory& backend = nullptr);
    // Serves an existing Provider whose prompts arrive in `prompts`.
    static std::unique_ptr<Harness> serve(std::shared_ptr<MemoryBackend> memory, Provider provider,
                                          std::shared_ptr<PromptQueue> prompts);

    TempDir tmp;
    std::shared_ptr<MemoryBackend> memory;
    std::shared_ptr<PromptQueue> prompts;
    Provider provider;
    LocalServer server;

    const std::string& socket() const { return server.path(); }
    std::shared_ptr<Prompt> next_prompt();
    template <class T>
    std::shared_ptr<T> next_prompt() {
        auto p = std::dynamic_pointer_cast<T>(next_prompt());
        if (!p) throw std::runtime_error("a prompt of another kind");
        return p;
    }
    void no_prompt();
    std::unique_ptr<LocalClient> connect() const;
    // Pairs a new Client, approving the pairing prompt.
    Paired pair();
    // Opens a connection and authenticates a paired Client.
    std::unique_ptr<LocalClient> login(const std::string& client_id, const Bytes& secret) const;
    // What a User grants when approving exactly what was asked (as the Rust tests and the demo do).
    GrantChoice as_requested(const PermissionRequest& r) const;
    // Requests `params` and approves them as requested; returns the completed Operation.
    json grant(LocalClient& c, json params);
    // Pairs a Client and grants it `scopes` on every regtest wallet.
    Paired client(const std::vector<std::string>& scopes = {});

    Harness(std::shared_ptr<MemoryBackend> memory, std::shared_ptr<PromptQueue> prompts, Provider provider);
};

}  // namespace pwc::test
