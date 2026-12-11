#include <cstdio>

#include "convert.hpp"
#include "internal.hpp"

namespace pwc::provider {

Prompt::Prompt(pwc_prompt* handle, Kind kind, std::string text)
    : handle_(handle), kind_(kind), text_(std::move(text)) {}

Prompt::~Prompt() { pwc_prompt_free(handle_); }

bool Prompt::is_withdrawn() const { return pwc_prompt_is_withdrawn(handle_); }

void Prompt::reject() { answer(false); }

void Prompt::answer(bool approve) { detail::check(pwc_prompt_answer(handle_, approve)); }

void Prompt::answer(const GrantChoice& choice) {
    detail::Views v;
    pwc_grant_choice c{};
    c.network = choice.network.c_str();
    c.scopes = v.strings(choice.scopes);
    c.wallet_ids = v.strings(choice.wallet_ids);
    c.account_ids = v.strings(choice.account_ids);
    c.has_expires_at = choice.expires_at.has_value();
    c.expires_at_ms = choice.expires_at ? detail::millis(*choice.expires_at) : 0;
    c.constraints = v.constraints(choice.constraints);
    detail::check(pwc_prompt_grant(handle_, &c));
}

namespace detail {
namespace {

std::shared_ptr<Prompt> make(pwc_prompt* handle, const pwc_prompt_info& info) {
    std::string text = str(info.text);
    switch (info.kind) {
        case PWC_PROMPT_PAIRING: {
            const pwc_pairing_request& r = *info.pairing;
            PairingRequest request{str(r.claimed_name), opt_str(r.claimed_description), str(r.pairing_code),
                                   peer_info(r.peer)};
            return std::make_shared<PairingPrompt>(handle, std::move(text), std::move(request));
        }
        case PWC_PROMPT_REMOTE_PAIRING: {
            const pwc_remote_pairing_request& r = *info.remote_pairing;
            RemotePairingRequest request{str(r.claimed_name), strings(r.relays), str(r.sas), str(r.client_key),
                                         r.delegator};
            return std::make_shared<RemotePairingPrompt>(handle, std::move(text), std::move(request));
        }
        case PWC_PROMPT_PERMISSION: {
            const pwc_permission_request& r = *info.permission;
            PermissionRequest request;
            request.requester = requester(r.requester);
            request.scopes = strings(r.scopes);
            request.network = opt_str(r.network);
            request.wallet_ids = strings(r.wallet_ids);
            request.account_ids = strings(r.account_ids);
            if (r.has_expires_at) request.expires_at = timestamp(r.expires_at_ms);
            request.constraints = constraints(r.constraints);
            return std::make_shared<PermissionPrompt>(handle, std::move(text), std::move(request));
        }
        case PWC_PROMPT_SIGN_PSBT: {
            const pwc_psbt_sign_request& r = *info.sign_psbt;
            PsbtSignRequest request;
            request.requester = requester(r.requester);
            request.account_id = str(r.account_id);
            request.network = str(r.network);
            request.inputs_to_sign = u32s(r.inputs_to_sign);
            request.input_count = r.input_count;
            request.outputs = items<OutputSummary>(r.outputs, r.outputs_len, [](const pwc_output_summary& o) {
                return OutputSummary{opt_str(o.address), str(o.script_pub_key), o.amount_sats, o.to_this_account};
            });
            request.fee_sats = r.fee_sats;
            request.fee_rate_sat_per_kvb = r.fee_rate_sat_per_kvb;
            request.psbt = bytes(r.psbt);
            return std::make_shared<PsbtSignPrompt>(handle, std::move(text), std::move(request));
        }
        default: {
            const pwc_message_sign_request& r = *info.sign_message;
            MessageSignRequest request;
            request.requester = requester(r.requester);
            request.account_id = str(r.account_id);
            request.network = str(r.network);
            request.address = str(r.address);
            if (r.message.len) request.message.assign(r.message.data, r.message.len);
            request.format = static_cast<MessageFormat>(r.format);
            return std::make_shared<MessageSignPrompt>(handle, std::move(text), std::move(request));
        }
    }
}

void on_prompt(void* ctx, pwc_prompt* handle, const pwc_prompt_info* info) {
    std::shared_ptr<Prompt> prompt;
    try {
        prompt = make(handle, *info);
    } catch (const std::exception& e) {
        pwc_prompt_free(handle);
        std::fprintf(stderr, "pwc-provider: a prompt was refused: %s\n", e.what());
        return;
    }
    try {
        (*static_cast<PromptHandler*>(ctx))(prompt);
        return;
    } catch (const std::exception& e) {
        std::fprintf(stderr, "pwc-provider: the prompt handler threw: %s\n", e.what());
    } catch (...) {
        std::fprintf(stderr, "pwc-provider: the prompt handler threw an exception\n");
    }
    pwc_prompt_answer(handle, false);
}

void release(void* ctx) { delete static_cast<PromptHandler*>(ctx); }

}  // namespace

CPromptHandler::CPromptHandler(PromptHandler handler)
    : table_{new PromptHandler(std::move(handler)), on_prompt, release} {}

CPromptHandler::~CPromptHandler() {
    if (!given_) release(table_.ctx);
}

}  // namespace detail
}  // namespace pwc::provider
