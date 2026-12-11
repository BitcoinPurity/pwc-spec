#include "convert.hpp"

namespace pwc::provider {

using detail::check;

// ---------------------------------------------------------------------------------------------------------------
// LocalServer

std::optional<std::string> LocalServer::default_directory() {
    std::optional<std::string> out;
    check(pwc_local_default_directory(&out, [](void* ctx, const char* dir) {
        *static_cast<std::optional<std::string>*>(ctx) = std::string(dir);
    }));
    return out;
}

LocalServer LocalServer::start(const Provider& provider, const std::string& provider_id) {
    return open(provider, nullptr, provider_id);
}

#ifndef _WIN32
LocalServer LocalServer::start_in(const Provider& provider, const std::string& dir, const std::string& provider_id) {
    return open(provider, dir.c_str(), provider_id);
}
#endif

LocalServer LocalServer::open(const Provider& provider, const char* dir, const std::string& provider_id) {
    pwc_local_server* handle = nullptr;
    check(pwc_local_server_start(provider.handle_, dir, provider_id.c_str(), &handle));
    return LocalServer(handle);
}

LocalServer::LocalServer(pwc_local_server* handle) : handle_(handle), path_(pwc_local_server_path(handle)) {}

LocalServer::LocalServer(LocalServer&& other) noexcept : handle_(other.handle_), path_(std::move(other.path_)) {
    other.handle_ = nullptr;
}

LocalServer& LocalServer::operator=(LocalServer&& other) noexcept {
    if (this != &other) {
        close();
        handle_ = other.handle_;
        path_ = std::move(other.path_);
        other.handle_ = nullptr;
    }
    return *this;
}

LocalServer::~LocalServer() { close(); }

void LocalServer::close() {
    pwc_local_server_close(handle_);
    handle_ = nullptr;
}

// ---------------------------------------------------------------------------------------------------------------
// RemoteServer

RemoteServer RemoteServer::start(const Provider& provider, const std::vector<std::string>& relays,
                                 const std::string& provider_id) {
    detail::Views v;
    pwc_remote_server* handle = nullptr;
    check(pwc_remote_server_start(provider.handle_, provider_id.c_str(), v.strings(relays), &handle));
    return RemoteServer(handle);
}

RemoteServer::RemoteServer(RemoteServer&& other) noexcept : handle_(other.handle_) { other.handle_ = nullptr; }

RemoteServer& RemoteServer::operator=(RemoteServer&& other) noexcept {
    if (this != &other) {
        pwc_remote_server_free(handle_);
        handle_ = other.handle_;
        other.handle_ = nullptr;
    }
    return *this;
}

RemoteServer::~RemoteServer() { pwc_remote_server_free(handle_); }

PairedClient RemoteServer::pair(const std::string& uri) {
    PairedClient out;
    check(pwc_remote_server_pair(handle_, uri.c_str(), &out, [](void* ctx, const pwc_paired_client* c) {
        *static_cast<PairedClient*>(ctx) = detail::paired_client(*c);
    }));
    return out;
}

void RemoteServer::close() { pwc_remote_server_close(handle_); }

// ---------------------------------------------------------------------------------------------------------------
// LoopbackRelay

LoopbackRelay LoopbackRelay::start(std::uint16_t port) {
    pwc_loopback_relay* handle = nullptr;
    check(pwc_loopback_relay_start(port, &handle));
    return LoopbackRelay(handle);
}

LoopbackRelay::LoopbackRelay(pwc_loopback_relay* handle) : handle_(handle), url_(pwc_loopback_relay_url(handle)) {}

LoopbackRelay::LoopbackRelay(LoopbackRelay&& other) noexcept : handle_(other.handle_), url_(std::move(other.url_)) {
    other.handle_ = nullptr;
}

LoopbackRelay& LoopbackRelay::operator=(LoopbackRelay&& other) noexcept {
    if (this != &other) {
        close();
        handle_ = other.handle_;
        url_ = std::move(other.url_);
        other.handle_ = nullptr;
    }
    return *this;
}

LoopbackRelay::~LoopbackRelay() { close(); }

void LoopbackRelay::close() {
    pwc_loopback_relay_close(handle_);
    handle_ = nullptr;
}

}  // namespace pwc::provider
