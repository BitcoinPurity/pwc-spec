#include <stdexcept>

#include "convert.hpp"

namespace pwc::provider {

std::string to_string(ErrorCode code) {
    static const char* const names[] = {
        "INVALID_ARGUMENT",
        "PAYLOAD_TOO_LARGE",
        "UNSUPPORTED_METHOD",
        "UNSUPPORTED_OPERATION",
        "UNSUPPORTED_PSBT_VERSION",
        "UNSUPPORTED_SCRIPT",
        "UNAUTHENTICATED",
        "PERMISSION_REQUIRED",
        "PERMISSION_REVOKED",
        "GRANT_NOT_FOUND",
        "GRANT_CONSTRAINT_VIOLATED",
        "USER_REJECTED",
        "WALLET_LOCKED",
        "WALLET_NOT_FOUND",
        "ACCOUNT_NOT_FOUND",
        "NETWORK_MISMATCH",
        "NETWORK_UNAVAILABLE",
        "SYNC_INCOMPLETE",
        "STATE_UNAVAILABLE",
        "SIGNER_UNAVAILABLE",
        "INSUFFICIENT_FUNDS",
        "POLICY_VIOLATION",
        "PSBT_VALIDATION_FAILED",
        "PSBT_CONFLICT",
        "TRANSACTION_REJECTED",
        "TRANSACTION_NOT_FOUND",
        "RESERVATION_NOT_FOUND",
        "OPERATION_NOT_FOUND",
        "OPERATION_NOT_CANCELABLE",
        "OPERATION_EXPIRED",
        "OPERATION_CANCELED",
        "IDEMPOTENCY_CONFLICT",
        "CURSOR_EXPIRED",
        "RATE_LIMITED",
        "PROVIDER_UNAVAILABLE",
        "INTERNAL_ERROR",
    };
    return names[static_cast<std::size_t>(code)];
}

PwcError::PwcError(ErrorCode code, const std::string& message, std::optional<std::string> details,
                   std::optional<bool> retryable)
    : std::runtime_error(message), code_(code), details_(std::move(details)), retryable_(retryable) {}

namespace detail {

void check(pwc_status status) {
    if (status == PWC_OK) return;
    const pwc_error* e = pwc_last_error();
    std::string message = e && e->message ? e->message : "pwc-provider failed";
    switch (status) {
        case PWC_INVALID_ARGUMENT:
            throw std::invalid_argument(message);
        case PWC_CORE_ERROR: {
            std::optional<bool> retryable;
            if (e->has_retryable) retryable = e->retryable;
            throw PwcError(static_cast<ErrorCode>(e->code), message, opt_str(e->details), retryable);
        }
        case PWC_STATE_ERROR:
            throw StateError(static_cast<StateError::Kind>(e->kind), message);
        case PWC_ENDPOINT_ERROR:
            throw EndpointError(static_cast<EndpointError::Kind>(e->kind), message, str(e->path));
        case PWC_REMOTE_ERROR:
            throw RemoteError(static_cast<RemoteError::Kind>(e->kind), message);
        case PWC_CLOSED:
            throw RemoteError(RemoteError::Kind::Closed, message);
        case PWC_ALREADY_ANSWERED:
            throw std::logic_error(message);
        default:
            throw std::runtime_error(message);
    }
}

}  // namespace detail
}  // namespace pwc::provider
