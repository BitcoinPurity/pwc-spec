// The relay and the REMOTE Client of the Rust tests (pwc-provider/examples/remote_peer.rs) as a process, which
// reports what it sees in JSON lines.
#pragma once

#include <string>
#include <vector>

#include "support/local_client.hpp"
#include "support/process.hpp"

namespace pwc::test {

class Peer {
public:
    explicit Peer(const std::vector<std::string>& options = {}) : process_(argv(options), Process::Options{}) {
        json first = next();
        uri = first["uri"];
        relay = first["relay"];
    }

    json next() {
        auto line = process_.read_line();
        if (!line) throw std::runtime_error("the peer ended");
        return json::parse(*line);
    }

    std::string uri;
    std::string relay;

private:
    static std::vector<std::string> argv(const std::vector<std::string>& options) {
        std::vector<std::string> a{PWC_REMOTE_PEER};
        a.insert(a.end(), options.begin(), options.end());
        return a;
    }
    Process process_;
};

}  // namespace pwc::test
