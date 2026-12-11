#include "convert.hpp"
#include "internal.hpp"

namespace pwc::provider {

using detail::check;

namespace {

RateLimit rate_limit(const pwc_rate_limit& r) { return {r.max, std::chrono::milliseconds(r.window_ms)}; }

pwc_rate_limit c_rate_limit(const RateLimit& r, const char* name) { return {r.max, detail::millis(r.window, name)}; }

pwc_config c_config(const Config& c) {
    const Limits& l = c.limits;
    pwc_config out{};
    out.provider_name = c.provider_name.c_str();
    out.provider_version = c.provider_version.c_str();
    out.limits = {l.max_page_size,     l.max_psbt_bytes,           l.max_combine_psbts,           l.max_raw_transaction_bytes,
                  l.max_message_bytes, l.max_concurrent_operations, l.operation_retention_seconds, l.high_fee_rate};
    out.hello_timeout_ms = detail::millis(c.hello_timeout, "hello_timeout");
    out.auth_timeout_ms = detail::millis(c.auth_timeout, "auth_timeout");
    out.pairing_timeout_ms = detail::millis(c.pairing_timeout, "pairing_timeout");
    out.approval_timeout_ms = detail::millis(c.approval_timeout, "approval_timeout");
    out.reservation_ttl_ms = detail::millis(c.reservation_ttl, "reservation_ttl");
    out.pairing_limit = c_rate_limit(c.pairing_limit, "pairing_limit.window");
    out.auth_failure_limit = c_rate_limit(c.auth_failure_limit, "auth_failure_limit.window");
    out.auth_failure_delay_ms = detail::millis(c.auth_failure_delay, "auth_failure_delay");
    out.prompt_limit = c_rate_limit(c.prompt_limit, "prompt_limit.window");
    out.event_buffer = c.event_buffer;
    out.delegation = c.delegation;
    return out;
}

Grant grant(const pwc_grant& g) {
    Grant out;
    out.grant_id = detail::str(g.grant_id);
    out.client_id = detail::str(g.client_id);
    out.network = detail::str(g.network);
    out.scopes = detail::strings(g.scopes);
    out.wallet_ids = detail::strings(g.wallet_ids);
    out.account_ids = detail::strings(g.account_ids);
    out.created_at = detail::timestamp(g.created_at_ms);
    if (g.has_expires_at) out.expires_at = detail::timestamp(g.expires_at_ms);
    out.status = static_cast<GrantStatus>(g.status);
    out.constraints = detail::constraints(g.constraints);
    return out;
}

template <class T>
void put(void* ctx, T value) {
    *static_cast<T*>(ctx) = std::move(value);
}

}  // namespace

Limits Limits::defaults() { return Config::defaults().limits; }

Config Config::defaults() {
    pwc_config c;
    pwc_config_default(&c);
    const pwc_limits& l = c.limits;
    Config out;
    out.provider_name = c.provider_name;
    out.provider_version = c.provider_version;
    out.limits = {l.max_page_size,     l.max_psbt_bytes,           l.max_combine_psbts,           l.max_raw_transaction_bytes,
                  l.max_message_bytes, l.max_concurrent_operations, l.operation_retention_seconds, l.high_fee_rate};
    out.hello_timeout = std::chrono::milliseconds(c.hello_timeout_ms);
    out.auth_timeout = std::chrono::milliseconds(c.auth_timeout_ms);
    out.pairing_timeout = std::chrono::milliseconds(c.pairing_timeout_ms);
    out.approval_timeout = std::chrono::milliseconds(c.approval_timeout_ms);
    out.reservation_ttl = std::chrono::milliseconds(c.reservation_ttl_ms);
    out.pairing_limit = rate_limit(c.pairing_limit);
    out.auth_failure_limit = rate_limit(c.auth_failure_limit);
    out.auth_failure_delay = std::chrono::milliseconds(c.auth_failure_delay_ms);
    out.prompt_limit = rate_limit(c.prompt_limit);
    out.event_buffer = c.event_buffer;
    out.delegation = c.delegation;
    return out;
}

Provider Provider::create(std::shared_ptr<WalletBackend> backend, Config config, PromptHandler prompts) {
    return open(std::move(backend), std::move(config), std::move(prompts), nullptr);
}

Provider Provider::with_state(std::shared_ptr<WalletBackend> backend, Config config, PromptHandler prompts,
                              const Bytes& snapshot) {
    return open(std::move(backend), std::move(config), std::move(prompts), &snapshot);
}

Provider Provider::open(std::shared_ptr<WalletBackend> backend, Config config, PromptHandler prompts,
                        const Bytes* snapshot) {
    if (!backend) throw std::invalid_argument("backend is null");
    if (!prompts) throw std::invalid_argument("the prompt handler is empty");
    pwc_config c = c_config(config);
    // A non-null pointer, also for an empty snapshot, asks for a restore.
    static const std::uint8_t empty = 0;
    const std::uint8_t* data = snapshot ? (snapshot->empty() ? &empty : snapshot->data()) : nullptr;
    std::size_t len = snapshot ? snapshot->size() : 0;
    detail::CPromptHandler handler(std::move(prompts));
    pwc_provider* handle = nullptr;
    if (auto memory = std::dynamic_pointer_cast<MemoryBackend>(backend)) {
        check(pwc_provider_create_memory(memory->handle_, &c, handler.table(), data, len, &handle));
        // The library holds its own reference to the in-memory wallet.
    } else {
        detail::CBackend table(std::move(backend));
        check(pwc_provider_create(table.table(), &c, handler.table(), data, len, &handle));
        table.given();
    }
    handler.given();
    return Provider(handle, std::move(config));
}

Provider::Provider(Provider&& other) noexcept : handle_(other.handle_), config_(std::move(other.config_)) {
    other.handle_ = nullptr;
}

Provider& Provider::operator=(Provider&& other) noexcept {
    if (this != &other) {
        pwc_provider_free(handle_);
        handle_ = other.handle_;
        config_ = std::move(other.config_);
        other.handle_ = nullptr;
    }
    return *this;
}

Provider::~Provider() { pwc_provider_free(handle_); }

Bytes Provider::save_state() const {
    Bytes out;
    check(pwc_provider_save_state(handle_, &out, [](void* ctx, const std::uint8_t* data, std::size_t len) {
        put(ctx, detail::bytes(data, len));
    }));
    return out;
}

std::vector<PairedClient> Provider::paired_clients() const {
    std::vector<PairedClient> out;
    check(pwc_provider_paired_clients(handle_, &out, [](void* ctx, const pwc_paired_client* p, std::size_t len) {
        put(ctx, detail::items<PairedClient>(p, len, detail::paired_client));
    }));
    return out;
}

std::vector<Grant> Provider::grants() const {
    std::vector<Grant> out;
    check(pwc_provider_grants(handle_, &out, [](void* ctx, const pwc_grant* p, std::size_t len) {
        put(ctx, detail::items<Grant>(p, len, grant));
    }));
    return out;
}

bool Provider::revoke_grant(const std::string& grant_id) const {
    bool revoked = false;
    check(pwc_provider_revoke_grant(handle_, grant_id.c_str(), &revoked));
    return revoked;
}

void Provider::unpair_client(const std::string& client_id) const {
    check(pwc_provider_unpair_client(handle_, client_id.c_str()));
}

std::vector<DelegatedPrincipal> Provider::delegated_principals(const std::string& client_id) const {
    std::vector<DelegatedPrincipal> out;
    check(pwc_provider_delegated_principals(
        handle_, client_id.c_str(), &out, [](void* ctx, const pwc_delegated_principal* p, std::size_t len) {
            put(ctx, detail::items<DelegatedPrincipal>(p, len, [](const pwc_delegated_principal& d) {
                    return DelegatedPrincipal{detail::str(d.client_id), detail::str(d.origin), d.is_private};
                }));
        }));
    return out;
}

bool Provider::revoke_delegated(const std::string& client_id) const {
    bool revoked = false;
    check(pwc_provider_revoke_delegated(handle_, client_id.c_str(), &revoked));
    return revoked;
}

void Provider::notify(const BackendEvent& event) const {
    pwc_backend_event e{};
    std::visit(
        [&e](const auto& v) {
            using T = std::decay_t<decltype(v)>;
            if constexpr (std::is_same_v<T, WalletLocked>) {
                e.kind = PWC_EVENT_WALLET_LOCKED;
                e.wallet_id = v.wallet_id.c_str();
            } else if constexpr (std::is_same_v<T, WalletUnlocked>) {
                e.kind = PWC_EVENT_WALLET_UNLOCKED;
                e.wallet_id = v.wallet_id.c_str();
            } else if constexpr (std::is_same_v<T, WalletSyncChanged>) {
                e.kind = PWC_EVENT_WALLET_SYNC_CHANGED;
                e.wallet_id = v.wallet_id.c_str();
            } else if constexpr (std::is_same_v<T, BalanceChanged>) {
                e.kind = PWC_EVENT_BALANCE_CHANGED;
                e.account_id = v.account_id.c_str();
            } else {
                e.kind = PWC_EVENT_TRANSACTION_CHANGED;
                e.account_id = v.account_id.c_str();
                e.txid = v.txid.c_str();
                e.status = detail::c_enum(v.status);
            }
        },
        event);
    check(pwc_provider_notify(handle_, &e));
}

}  // namespace pwc::provider
