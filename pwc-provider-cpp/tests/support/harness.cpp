#include "support/harness.hpp"

#include <algorithm>
#include <random>
#include <stdexcept>

#include "support/sha256.hpp"

namespace pwc::test {

std::string random_suffix() {
    static std::mutex mutex;
    static std::mt19937_64 rng{std::random_device{}()};
    std::lock_guard<std::mutex> lock(mutex);
    std::uint64_t v = rng();
    Bytes b(8);
    for (int i = 0; i < 8; ++i) b[i] = static_cast<std::uint8_t>(v >> (8 * i));
    return to_hex(b);
}

TempDir::TempDir() {
    // Short: socket paths are limited to 104 bytes on macOS.
#ifdef _WIN32
    path_ = std::filesystem::temp_directory_path() / ("pwc-" + random_suffix());
#else
    path_ = std::filesystem::path("/tmp") / ("pwc-" + random_suffix());
#endif
    std::filesystem::create_directory(path_);
}

TempDir::~TempDir() {
    std::error_code ignored;
    std::filesystem::remove_all(path_, ignored);
}

void PromptQueue::push(std::shared_ptr<Prompt> prompt) {
    std::lock_guard<std::mutex> lock(mutex_);
    prompts_.push_back(std::move(prompt));
    cv_.notify_all();
}

std::shared_ptr<Prompt> PromptQueue::poll(std::chrono::milliseconds timeout) {
    std::unique_lock<std::mutex> lock(mutex_);
    if (!cv_.wait_for(lock, timeout, [this] { return !prompts_.empty(); })) return nullptr;
    auto p = std::move(prompts_.front());
    prompts_.pop_front();
    return p;
}

PromptHandler PromptQueue::into(const std::shared_ptr<PromptQueue>& queue) {
    return [queue](std::shared_ptr<Prompt> p) { queue->push(std::move(p)); };
}

LocalServer start_server(const Provider& provider, const TempDir& tmp) {
#ifdef _WIN32
    (void)tmp;
    return LocalServer::start(provider, "pwc-test-" + random_suffix());
#else
    return LocalServer::start_in(provider, tmp / "run");
#endif
}

void reject_all(std::shared_ptr<Prompt> prompt) { prompt->reject(); }

Harness::Harness(std::shared_ptr<MemoryBackend> memory, std::shared_ptr<PromptQueue> prompts, Provider provider)
    : memory(std::move(memory)),
      prompts(std::move(prompts)),
      provider(std::move(provider)),
      server(start_server(this->provider, tmp)) {}

std::unique_ptr<Harness> Harness::start(Config config, const BackendFactory& backend) {
    auto memory = MemoryBackend::demo();
    auto prompts = std::make_shared<PromptQueue>();
    std::shared_ptr<WalletBackend> b = backend ? backend(memory) : memory;
    auto provider = Provider::create(b, std::move(config), PromptQueue::into(prompts));
    return std::make_unique<Harness>(memory, prompts, std::move(provider));
}

std::unique_ptr<Harness> Harness::serve(std::shared_ptr<MemoryBackend> memory, Provider provider,
                                        std::shared_ptr<PromptQueue> prompts) {
    return std::make_unique<Harness>(std::move(memory), std::move(prompts), std::move(provider));
}

std::shared_ptr<Prompt> Harness::next_prompt() {
    auto p = prompts->poll(std::chrono::seconds(5));
    if (!p) throw std::runtime_error("no prompt in time");
    return p;
}

void Harness::no_prompt() {
    auto p = prompts->poll(std::chrono::milliseconds(200));
    if (p) throw std::runtime_error("unexpected prompt: " + p->text());
}

std::unique_ptr<LocalClient> Harness::connect() const { return std::make_unique<LocalClient>(socket()); }

Paired Harness::pair() {
    auto c = connect();
    c->hello();
    auto id = c->send_request("local.pair", {{"client_name", "Test client"}, {"pairing_code", "123456"}});
    next_prompt<PairingPrompt>()->approve();
    json r = c->response(id)["result"];
    return {std::move(c), r["client_id"].get<std::string>(), from_hex(r["client_secret"].get<std::string>())};
}

std::unique_ptr<LocalClient> Harness::login(const std::string& client_id, const Bytes& secret) const {
    auto c = connect();
    json r = c->authenticate(c->hello(), client_id, secret);
    if (!r.contains("result")) throw std::runtime_error("authentication failed: " + r.dump());
    return c;
}

GrantChoice Harness::as_requested(const PermissionRequest& r) const {
    std::string network = r.network.value_or("regtest");
    std::vector<std::string> wallets = r.wallet_ids;
    if (wallets.empty() && r.account_ids.empty()) {
        for (const auto& w : memory->wallets()) {
            if (w.network == network) wallets.push_back(w.wallet_id);
        }
    }
    return {network, r.scopes, wallets, r.account_ids, r.expires_at, r.constraints};
}

json Harness::grant(LocalClient& c, json params) {
    if (!params.contains("idempotency_key")) params["idempotency_key"] = "k-" + random_suffix();
    json op = c.ok("session.requestPermissions", params);
    auto p = next_prompt<PermissionPrompt>();
    p->grant(as_requested(p->request()));
    json done = c.wait_for(op["operation_id"].get<std::string>());
    if (done["state"] != "completed") throw std::runtime_error("grant not completed: " + done.dump());
    return done;
}

Paired Harness::client(const std::vector<std::string>& scopes) {
    Paired p = pair();
    if (!scopes.empty()) {
        grant(*p.client, {{"scopes", scopes}});
        if (std::find(scopes.begin(), scopes.end(), "events:read") != scopes.end()) {
            json e = p.client->next_event();
            if (e["event_type"] != "operation.stateChanged") throw std::runtime_error("unexpected event " + e.dump());
        }
    }
    return p;
}

}  // namespace pwc::test
