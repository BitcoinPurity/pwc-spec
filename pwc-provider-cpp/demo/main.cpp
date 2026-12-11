// Demo PWC Provider backed by the in-memory wallet, on LOCAL and, with --relay or the loopback relay, on REMOTE.
//
// Usage: pwc-provider-cpp-demo [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]...
// [--loopback-relay | --loopback-relay-port N] [--delegation]
//
// --dir is for macOS and Linux, Windows endpoints being named pipes. A line on standard input that starts with
// pwc-remote:// is the pairing URI of a REMOTE Client; any other line answers a prompt. --loopback-relay runs a
// relay on 127.0.0.1, port 27180 or that of --loopback-relay-port, for REMOTE Clients on this computer such as a
// browser extension, and pairs through it too. --delegation lets Clients pair as delegators, which act on behalf of
// websites.
#include <charconv>
#include <chrono>
#include <condition_variable>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <iostream>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <vector>

#include "pwc/provider.hpp"

using namespace pwc::provider;

namespace {

void say(const std::string& line) { std::fputs((line + "\n").c_str(), stderr); }

[[noreturn]] void usage() {
    say("usage: pwc-provider-cpp-demo [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]..."
        " [--loopback-relay | --loopback-relay-port N] [--delegation]");
    std::exit(2);
}

template <class T>
T number(const std::string& s) {
    T value{};
    auto [end, error] = std::from_chars(s.data(), s.data() + s.size(), value);
    if (error != std::errc() || end != s.data() + s.size()) usage();
    return value;
}

// The lines of standard input that answer prompts; empty once it ended.
class Answers {
public:
    void push(std::optional<std::string> line) {
        std::lock_guard<std::mutex> lock(mutex_);
        lines_.push_back(std::move(line));
        cv_.notify_one();
    }
    std::optional<std::string> take() {
        std::unique_lock<std::mutex> lock(mutex_);
        cv_.wait(lock, [this] { return !lines_.empty(); });
        auto line = std::move(lines_.front());
        // The end stays: it answers every later prompt too.
        if (line) lines_.pop_front();
        return line;
    }

private:
    std::mutex mutex_;
    std::condition_variable cv_;
    std::deque<std::optional<std::string>> lines_;
};

// Grants what was requested: the requested network or regtest, and the requested wallets and accounts or every
// wallet of that network.
GrantChoice as_requested(WalletBackend& backend, const PermissionRequest& r) {
    GrantChoice c;
    c.network = r.network.value_or("regtest");
    c.scopes = r.scopes;
    c.wallet_ids = r.wallet_ids;
    c.account_ids = r.account_ids;
    if (c.wallet_ids.empty() && c.account_ids.empty()) {
        for (const WalletInfo& w : backend.wallets()) {
            if (w.network == c.network) c.wallet_ids.push_back(w.wallet_id);
        }
    }
    c.expires_at = r.expires_at;
    c.constraints = r.constraints;
    return c;
}

void answer(WalletBackend& backend, const std::shared_ptr<Prompt>& prompt, bool yes) {
    if (!yes) {
        prompt->reject();
    } else if (auto p = std::dynamic_pointer_cast<PairingPrompt>(prompt)) {
        p->approve();
    } else if (auto p = std::dynamic_pointer_cast<RemotePairingPrompt>(prompt)) {
        p->approve();
    } else if (auto p = std::dynamic_pointer_cast<PermissionPrompt>(prompt)) {
        p->grant(as_requested(backend, p->request()));
    } else if (auto p = std::dynamic_pointer_cast<PsbtSignPrompt>(prompt)) {
        p->approve();
    } else if (auto p = std::dynamic_pointer_cast<MessageSignPrompt>(prompt)) {
        p->approve();
    }
}

PromptHandler approve_automatically(std::shared_ptr<WalletBackend> backend, std::chrono::milliseconds delay) {
    return [backend, delay](std::shared_ptr<Prompt> prompt) {
        say("[auto-approve]\n" + prompt->text());
        std::thread([backend, delay, prompt] {
            std::this_thread::sleep_for(delay);
            answer(*backend, prompt, true);
        }).detach();
    };
}

PromptHandler ask(std::shared_ptr<WalletBackend> backend, std::shared_ptr<Answers> answers) {
    return [backend, answers](std::shared_ptr<Prompt> prompt) {
        say("\n" + prompt->text() + "\nApprove? [y/N] ");
        auto line = answers->take();
        answer(*backend, prompt, line && (*line == "y" || *line == "Y"));
    };
}

std::string trim(const std::string& s) {
    auto first = s.find_first_not_of(" \t\r\n");
    if (first == std::string::npos) return "";
    return s.substr(first, s.find_last_not_of(" \t\r\n") - first + 1);
}

// Reads standard input: a pairing URI starts a REMOTE pairing, any other line answers a prompt.
void read_input(RemoteServer* remote, const std::shared_ptr<Answers>& answers) {
    for (std::string read; std::getline(std::cin, read);) {
        std::string line = trim(read);
        if (line.rfind("pwc-remote://", 0) != 0) {
            answers->push(line);
        } else if (!remote) {
            say("pwc-provider: pass --relay URL or --loopback-relay to pair with a REMOTE Client");
        } else {
            // On its own thread: the pairing waits for the answer to its prompt, which is read here.
            std::thread([remote, line] {
                try {
                    PairedClient c = remote->pair(line);
                    say("pwc-provider: paired with \"" + c.claimed_name + "\" as " + c.client_id);
                } catch (const RemoteError& e) {
                    say(std::string("pwc-provider: ") + e.what());
                }
            }).detach();
        }
    }
    answers->push(std::nullopt);
}

volatile std::sig_atomic_t stop_requested = 0;

extern "C" void on_signal(int) { stop_requested = 1; }

}  // namespace

int main(int argc, char** argv) {
    std::optional<std::string> dir;
    std::vector<std::string> relays;
    bool automatic = false;
    std::chrono::milliseconds delay(300);
    std::optional<std::uint16_t> loopback_port;
    bool delegation = false;
    for (int i = 1; i < argc; i++) {
        std::string option = argv[i];
        if (option == "--loopback-relay") {
            loopback_port = LoopbackRelay::DEFAULT_PORT;
            continue;
        }
        if (option == "--delegation") {
            delegation = true;
            continue;
        }
        if (i + 1 >= argc) usage();
        std::string value = argv[++i];
        if (option == "--dir") {
            dir = value;
        } else if (option == "--relay") {
            relays.push_back(value);
        } else if (option == "--approve") {
            if (value != "ask" && value != "auto") usage();
            automatic = value == "auto";
        } else if (option == "--approve-delay-ms") {
            delay = std::chrono::milliseconds(number<std::int64_t>(value));
        } else if (option == "--loopback-relay-port") {
            loopback_port = number<std::uint16_t>(value);
        } else {
            usage();
        }
    }
#ifdef _WIN32
    if (dir) {
        say("pwc-provider: Windows endpoints are named pipes and have no directory");
        return 1;
    }
#endif

    std::shared_ptr<MemoryBackend> backend = MemoryBackend::demo();
    auto answers = std::make_shared<Answers>();
    PromptHandler prompts = automatic ? approve_automatically(backend, delay) : ask(backend, answers);
    Config config = Config::defaults();
    config.delegation = delegation;
    Provider provider = Provider::create(backend, config, prompts);
    std::optional<LocalServer> server;
    try {
#ifdef _WIN32
        server = LocalServer::start(provider);
#else
        server = dir ? LocalServer::start_in(provider, *dir) : LocalServer::start(provider);
#endif
    } catch (const EndpointError& e) {
        say(std::string("pwc-provider: ") + e.what());
        return 1;
    }
    say("pwc-provider listening on " + server->path());
    std::optional<LoopbackRelay> loopback;
    if (loopback_port) {
        try {
            loopback = LoopbackRelay::start(*loopback_port);
        } catch (const EndpointError& e) {
            say(std::string("pwc-provider: ") + e.what());
            return 1;
        }
        say("pwc-provider runs a loopback relay at " + loopback->url());
        relays.push_back(loopback->url());
    }
    std::optional<RemoteServer> remote;
    if (!relays.empty()) {
        try {
            remote = RemoteServer::start(provider, relays);
        } catch (const RemoteError& e) {
            say(std::string("pwc-provider: ") + e.what());
            return 1;
        }
        std::string list;
        for (const std::string& r : relays) list += (list.empty() ? "" : ", ") + r;
        say("pwc-provider pairs through " + list);
    }
    RemoteServer* pairing = remote ? &*remote : nullptr;
    std::thread([pairing, answers] { read_input(pairing, answers); }).detach();
    if (automatic) say("WARNING: --approve auto approves every pairing and request without asking. Test use only.");

    std::signal(SIGINT, on_signal);
    std::signal(SIGTERM, on_signal);
    while (!stop_requested) std::this_thread::sleep_for(std::chrono::milliseconds(100));
    server->close();
    if (loopback) loopback->close();
    // Threads still wait on standard input and on prompts: end the process without running destructors.
    std::fflush(stderr);
    std::_Exit(0);
}
