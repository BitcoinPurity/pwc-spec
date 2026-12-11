// A LOCAL Client for tests: JSON-RPC over the Unix socket or the Windows pipe, with events kept aside.
#pragma once

#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <deque>
#include <mutex>
#include <optional>
#include <string>
#include <thread>

#include <nlohmann/json.hpp>

#include "pwc/provider.hpp"

namespace pwc::test {

using json = nlohmann::json;

class LocalClient {
public:
    explicit LocalClient(const std::string& path);
    ~LocalClient();
    LocalClient(const LocalClient&) = delete;
    LocalClient& operator=(const LocalClient&) = delete;

    void send(const json& frame);
    std::int64_t send_request(const std::string& method, const json& params);
    // The next frame, or empty at the end of the stream; fails the test after 5 s.
    std::optional<json> recv();
    // True if the Provider closes the connection without sending another frame.
    bool closed();
    json response(std::int64_t id);
    json call(const std::string& method, const json& params);
    // The result; throws std::runtime_error on an error response.
    json ok(const std::string& method, const json& params);
    // The error code of a failed call; throws std::runtime_error on success.
    std::string fails(const std::string& method, const json& params);
    static std::string code(const json& response);
    json next_event();
    // Throws if a frame arrives within 200 ms.
    void no_event();
    json hello();
    // The raw response to local.authenticate; a successful one has its server proof checked.
    json authenticate(const json& hello, const std::string& client_id, const provider::Bytes& secret);
    // Polls operation.get until the Operation is terminal.
    json wait_for(const std::string& operation_id);
    void close();

private:
    void read_loop();
    std::optional<json> pop(std::chrono::milliseconds timeout, bool& timed_out);
    void write_all(const std::string& data);

#ifdef _WIN32
    void* pipe_ = nullptr;
    void* stop_ = nullptr;
#else
    int fd_ = -1;
#endif
    std::thread reader_;
    std::mutex mutex_;
    std::condition_variable cv_;
    std::deque<std::optional<json>> frames_;
    std::deque<json> events_;
    std::int64_t next_id_ = 1;
    bool closed_ = false;
};

}  // namespace pwc::test
