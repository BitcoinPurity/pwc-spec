#include "support/local_client.hpp"

#include <stdexcept>

#include "support/sha256.hpp"

#ifdef _WIN32
#include <windows.h>
#else
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#include <cerrno>
#include <cstring>
#endif

namespace pwc::test {

namespace {

constexpr std::chrono::seconds FRAME_TIMEOUT{5};

#ifdef _WIN32
std::wstring widen(const std::string& s) {
    int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    std::wstring w(n, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), n);
    return w;
}

// Waits for an overlapped operation; false if the pipe is broken or closed.
bool finish(HANDLE pipe, OVERLAPPED& ov, BOOL started, DWORD& n) {
    if (!started && GetLastError() != ERROR_IO_PENDING) return false;
    return GetOverlappedResult(pipe, &ov, &n, TRUE) != 0;
}
#endif

provider::Bytes proof(const provider::Bytes& key, const std::string& label, const provider::Bytes& first,
                      const provider::Bytes& second, const std::string& client_id) {
    provider::Bytes data(label.begin(), label.end());
    data.push_back(0);
    data.insert(data.end(), first.begin(), first.end());
    data.insert(data.end(), second.begin(), second.end());
    data.insert(data.end(), client_id.begin(), client_id.end());
    return hmac_sha256(key, data);
}

}  // namespace

LocalClient::LocalClient(const std::string& path) {
#ifdef _WIN32
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    std::wstring name = widen(path);
    for (;;) {
        HANDLE h = CreateFileW(name.c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
                               FILE_FLAG_OVERLAPPED, nullptr);
        if (h != INVALID_HANDLE_VALUE) {
            pipe_ = h;
            stop_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            break;
        }
        if (GetLastError() != ERROR_PIPE_BUSY || std::chrono::steady_clock::now() > deadline) {
            throw std::runtime_error("cannot open " + path + ": error " + std::to_string(GetLastError()));
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
#else
    fd_ = ::socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd_ < 0) throw std::runtime_error(std::string("socket: ") + std::strerror(errno));
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    if (path.size() >= sizeof(addr.sun_path)) throw std::runtime_error("socket path too long: " + path);
    std::memcpy(addr.sun_path, path.c_str(), path.size() + 1);
    if (::connect(fd_, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) != 0) {
        int e = errno;
        ::close(fd_);
        fd_ = -1;
        throw std::runtime_error("cannot connect to " + path + ": " + std::strerror(e));
    }
#endif
    reader_ = std::thread([this] { read_loop(); });
}

LocalClient::~LocalClient() { close(); }

void LocalClient::close() {
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (closed_) return;
        closed_ = true;
    }
#ifdef _WIN32
    SetEvent(static_cast<HANDLE>(stop_));
    reader_.join();
    CloseHandle(static_cast<HANDLE>(stop_));
    CloseHandle(static_cast<HANDLE>(pipe_));
#else
    ::shutdown(fd_, SHUT_RDWR);
    reader_.join();
    ::close(fd_);
#endif
}

void LocalClient::read_loop() {
    std::string buffer;
    char chunk[4096];
    for (;;) {
#ifdef _WIN32
        HANDLE h = static_cast<HANDLE>(pipe_);
        OVERLAPPED ov{};
        ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        DWORD n = 0;
        bool ok = ReadFile(h, chunk, sizeof(chunk), nullptr, &ov) || GetLastError() == ERROR_IO_PENDING;
        if (ok) {
            HANDLE waits[2] = {ov.hEvent, static_cast<HANDLE>(stop_)};
            if (WaitForMultipleObjects(2, waits, FALSE, INFINITE) != WAIT_OBJECT_0) CancelIoEx(h, &ov);
            ok = GetOverlappedResult(h, &ov, &n, TRUE) != 0;
        }
        CloseHandle(ov.hEvent);
        if (!ok || n == 0) break;
#else
        ssize_t n = ::read(fd_, chunk, sizeof(chunk));
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
#endif
        buffer.append(chunk, static_cast<std::size_t>(n));
        for (std::size_t nl; (nl = buffer.find('\n')) != std::string::npos;) {
            json frame = json::parse(buffer.substr(0, nl));
            buffer.erase(0, nl + 1);
            std::lock_guard<std::mutex> lock(mutex_);
            frames_.push_back(std::move(frame));
            cv_.notify_all();
        }
    }
    std::lock_guard<std::mutex> lock(mutex_);
    frames_.push_back(std::nullopt);
    cv_.notify_all();
}

void LocalClient::write_all(const std::string& data) {
#ifdef _WIN32
    HANDLE h = static_cast<HANDLE>(pipe_);
    std::size_t off = 0;
    while (off < data.size()) {
        OVERLAPPED ov{};
        ov.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        DWORD n = 0;
        bool ok = finish(h, ov, WriteFile(h, data.data() + off, static_cast<DWORD>(data.size() - off), nullptr, &ov), n);
        CloseHandle(ov.hEvent);
        if (!ok) throw std::runtime_error("write failed: error " + std::to_string(GetLastError()));
        off += n;
    }
#else
    std::size_t off = 0;
    while (off < data.size()) {
        ssize_t n = ::send(fd_, data.data() + off, data.size() - off, MSG_NOSIGNAL);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) throw std::runtime_error(std::string("write failed: ") + std::strerror(errno));
        off += static_cast<std::size_t>(n);
    }
#endif
}

void LocalClient::send(const json& frame) { write_all(frame.dump() + "\n"); }

std::int64_t LocalClient::send_request(const std::string& method, const json& params) {
    std::int64_t id = next_id_++;
    send({{"jsonrpc", "2.0"}, {"id", id}, {"method", method}, {"params", params}});
    return id;
}

std::optional<json> LocalClient::pop(std::chrono::milliseconds timeout, bool& timed_out) {
    std::unique_lock<std::mutex> lock(mutex_);
    timed_out = !cv_.wait_for(lock, timeout, [this] { return !frames_.empty(); });
    if (timed_out) return std::nullopt;
    auto f = std::move(frames_.front());
    frames_.pop_front();
    return f;
}

std::optional<json> LocalClient::recv() {
    bool timed_out = false;
    auto f = pop(FRAME_TIMEOUT, timed_out);
    if (timed_out) throw std::runtime_error("no frame in time");
    return f;
}

bool LocalClient::closed() { return !recv().has_value(); }

namespace {
bool is_event(const json& f) { return f.value("method", "") == "pwc.event"; }
}  // namespace

json LocalClient::response(std::int64_t id) {
    for (;;) {
        auto f = recv();
        if (!f) throw std::runtime_error("connection closed");
        if (is_event(*f)) {
            events_.push_back((*f)["params"]);
            continue;
        }
        if (!f->contains("id") || (*f)["id"] != id) throw std::runtime_error("unexpected frame " + f->dump());
        return *f;
    }
}

json LocalClient::call(const std::string& method, const json& params) { return response(send_request(method, params)); }

json LocalClient::ok(const std::string& method, const json& params) {
    json r = call(method, params);
    if (!r.contains("result")) throw std::runtime_error(method + " failed: " + r.dump());
    return r["result"];
}

std::string LocalClient::fails(const std::string& method, const json& params) {
    json r = call(method, params);
    if (!r.contains("error")) throw std::runtime_error(method + " unexpectedly succeeded: " + r.dump());
    return code(r);
}

std::string LocalClient::code(const json& response) {
    auto e = response.find("error");
    if (e == response.end()) return "";
    auto d = e->find("data");
    if (d == e->end() || !d->contains("code")) return "";
    return (*d)["code"].get<std::string>();
}

json LocalClient::next_event() {
    if (!events_.empty()) {
        json e = events_.front();
        events_.pop_front();
        return e;
    }
    for (;;) {
        auto f = recv();
        if (!f) throw std::runtime_error("connection closed");
        if (is_event(*f)) return (*f)["params"];
    }
}

void LocalClient::no_event() {
    if (!events_.empty()) throw std::runtime_error("unexpected event " + events_.front().dump());
    bool timed_out = false;
    auto f = pop(std::chrono::milliseconds(200), timed_out);
    if (!timed_out) throw std::runtime_error("unexpected frame " + (f ? f->dump() : std::string("<end of stream>")));
}

json LocalClient::hello() { return ok("local.hello", {{"protocols", {"pwc-local/1"}}}); }

json LocalClient::authenticate(const json& hello, const std::string& client_id, const provider::Bytes& secret) {
    provider::Bytes server_nonce = from_hex(hello["server_nonce"].get<std::string>());
    provider::Bytes client_nonce(32, 7);
    provider::Bytes p = proof(secret, "PWC-LOCAL-1 client", server_nonce, client_nonce, client_id);
    json r = call("local.authenticate",
                  {{"client_id", client_id}, {"client_nonce", to_hex(client_nonce)}, {"client_proof", to_hex(p)}});
    if (r.contains("result")) {
        provider::Bytes expected = proof(secret, "PWC-LOCAL-1 provider", client_nonce, server_nonce, client_id);
        if (r["result"]["server_proof"] != to_hex(expected)) throw std::runtime_error("wrong server proof");
    }
    return r;
}

json LocalClient::wait_for(const std::string& operation_id) {
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    for (;;) {
        json op = ok("operation.get", {{"operation_id", operation_id}});
        std::string s = op["state"].get<std::string>();
        if (s == "completed" || s == "rejected" || s == "expired" || s == "canceled" || s == "failed") return op;
        if (std::chrono::steady_clock::now() > deadline) {
            throw std::runtime_error("Operation " + operation_id + " still " + s);
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
}

}  // namespace pwc::test
