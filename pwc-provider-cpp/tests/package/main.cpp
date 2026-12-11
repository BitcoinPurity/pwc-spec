#include <cstdio>

#include "pwc/provider.hpp"

using namespace pwc::provider;

int main() {
    auto memory = MemoryBackend::demo();
    Provider provider = Provider::create(memory, Config::defaults(), [](std::shared_ptr<Prompt> p) { p->reject(); });
    LoopbackRelay relay = LoopbackRelay::start(0);
    if (memory->wallets().empty() || provider.save_state().empty() || provider.config().provider_name != "PWC Provider" ||
        relay.url().rfind("ws://127.0.0.1:", 0) != 0) {
        return 1;
    }
    std::puts("pwc-provider-cpp package works");
    return 0;
}
