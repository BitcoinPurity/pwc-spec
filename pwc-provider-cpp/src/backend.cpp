// The pwc_backend callbacks that call a C++ WalletBackend.
#include <cstdio>

#include "convert.hpp"
#include "internal.hpp"

namespace pwc::provider {

std::optional<WalletInfo> WalletBackend::wallet(const std::string& wallet_id) {
    for (WalletInfo& w : wallets()) {
        if (w.wallet_id == wallet_id) return std::move(w);
    }
    return std::nullopt;
}

namespace detail {
namespace {

WalletBackend& backend(void* ctx) { return **static_cast<std::shared_ptr<WalletBackend>*>(ctx); }

// Runs a backend method; a PwcError becomes the result's error, any other exception is printed.
template <class F>
void run(const char* method, pwc_result* out, F f) {
    try {
        f();
    } catch (const PwcError& e) {
        const auto& details = e.details();
        pwc_result_error(out, c_enum(e.code()), e.what(), details ? details->c_str() : nullptr,
                         e.retryable().has_value(), e.retryable().value_or(false));
    } catch (const std::exception& e) {
        std::fprintf(stderr, "pwc-provider: the C++ wallet backend's %s threw: %s\n", method, e.what());
    } catch (...) {
        std::fprintf(stderr, "pwc-provider: the C++ wallet backend's %s threw an exception\n", method);
    }
}

void put_wallet(pwc_result* out, const std::optional<WalletInfo>& w) {
    if (!w) return;
    Views v;
    pwc_wallet_info info = v.wallet_info(*w);
    pwc_result_wallet(out, &info);
}

template <class T, class C, class F>
std::vector<C> views(const std::vector<T>& items, F f) {
    std::vector<C> out;
    out.reserve(items.size());
    for (const T& i : items) out.push_back(f(i));
    return out;
}

const pwc_backend TABLE = {
    nullptr,
    [](void* ctx, pwc_result* out) {
        run("wallets", out, [&] {
            auto wallets = backend(ctx).wallets();
            Views v;
            auto items = views<WalletInfo, pwc_wallet_info>(wallets, [&](const WalletInfo& w) { return v.wallet_info(w); });
            pwc_result_wallets(out, items.data(), items.size());
        });
    },
    [](void* ctx, const char* wallet_id, pwc_result* out) {
        run("wallet", out, [&] { put_wallet(out, backend(ctx).wallet(wallet_id)); });
    },
    [](void* ctx, const char* account_id, pwc_result* out) {
        run("account", out, [&] {
            auto a = backend(ctx).account(account_id);
            if (!a) return;
            Views v;
            pwc_account_info info = v.account_info(*a);
            pwc_result_account(out, &info);
        });
    },
    [](void* ctx, const char* account_id, pwc_outpoints reserved, pwc_result* out) {
        run("balance", out, [&] {
            Balance b = backend(ctx).balance(account_id, outpoint_set(reserved));
            Views v;
            pwc_balance c = v.balance(b);
            pwc_result_balance(out, &c);
        });
    },
    [](void* ctx, const char* account_id, pwc_result* out) {
        run("receive_address", out, [&] {
            AddressRecord r = backend(ctx).receive_address(account_id);
            Views v;
            pwc_address_record c = v.address_record(r);
            pwc_result_address(out, &c);
        });
    },
    [](void* ctx, const char* account_id, const char* label, pwc_result* out) {
        run("create_address", out, [&] {
            AddressRecord r = backend(ctx).create_address(account_id, opt_str(label));
            Views v;
            pwc_address_record c = v.address_record(r);
            pwc_result_address(out, &c);
        });
    },
    [](void* ctx, const char* account_id, pwc_result* out) {
        run("addresses", out, [&] {
            auto records = backend(ctx).addresses(account_id);
            Views v;
            auto items = views<AddressRecord, pwc_address_record>(
                records, [&](const AddressRecord& r) { return v.address_record(r); });
            pwc_result_addresses(out, items.data(), items.size());
        });
    },
    [](void* ctx, const char* account_id, pwc_outpoints reserved, pwc_result* out) {
        run("utxos", out, [&] {
            auto utxos = backend(ctx).utxos(account_id, outpoint_set(reserved));
            Views v;
            auto items = views<Utxo, pwc_utxo>(utxos, [&](const Utxo& u) { return v.utxo(u); });
            pwc_result_utxos(out, items.data(), items.size());
        });
    },
    [](void* ctx, const char* account_id, pwc_result* out) {
        run("transactions", out, [&] {
            auto records = backend(ctx).transactions(account_id);
            Views v;
            auto items = views<TransactionRecord, pwc_transaction_record>(
                records, [&](const TransactionRecord& r) { return v.transaction_record(r); });
            pwc_result_transactions(out, items.data(), items.size());
        });
    },
    [](void* ctx, const char* account_id, pwc_bytes script, pwc_result* out) {
        run("owns_script", out, [&] { pwc_result_bool(out, backend(ctx).owns_script(account_id, bytes(script))); });
    },
    [](void* ctx, const char* account_id, const pwc_outpoint* outpoint, pwc_result* out) {
        run("is_unspent", out, [&] {
            pwc_result_bool(out, backend(ctx).is_unspent(account_id, OutPoint{str(outpoint->txid), outpoint->vout}));
        });
    },
    [](void* ctx, const char* network, std::uint64_t target_blocks, pwc_result* out) {
        run("fee_estimate", out, [&] {
            auto fee = backend(ctx).fee_estimate(network, target_blocks);
            if (fee) pwc_result_u64(out, *fee);
        });
    },
    [](void* ctx, const char* account_id, const pwc_create_request* request, pwc_outpoints excluded,
       pwc_result* out) {
        run("create_psbt", out, [&] {
            CreatedPsbt c = backend(ctx).create_psbt(account_id, create_request(*request), outpoint_set(excluded));
            Views v;
            pwc_created_psbt view = v.created_psbt(c);
            pwc_result_created_psbt(out, &view);
        });
    },
    [](void* ctx, const char* account_id, const pwc_outpoint* outpoint, pwc_result* out) {
        run("owned_output", out, [&] {
            auto t = backend(ctx).owned_output(account_id, OutPoint{str(outpoint->txid), outpoint->vout});
            if (!t) return;
            Views v;
            pwc_txout view = v.txout(*t);
            pwc_result_txout(out, &view);
        });
    },
    [](void* ctx, const char* account_id, pwc_bytes psbt, pwc_u32s inputs, pwc_result* out) {
        run("sign_psbt", out, [&] {
            SignedPsbt s = backend(ctx).sign_psbt(account_id, bytes(psbt), u32s(inputs));
            Views v;
            pwc_signed_psbt view = v.signed_psbt(s);
            pwc_result_signed_psbt(out, &view);
        });
    },
    [](void* ctx, const char* account_id, pwc_bytes script, pwc_str message, pwc_message_format format,
       pwc_result* out) {
        run("sign_message", out, [&] {
            std::string text = message.len ? std::string(message.data, message.len) : std::string();
            Bytes signature = backend(ctx).sign_message(account_id, bytes(script), text,
                                                        static_cast<MessageFormat>(format));
            pwc_result_bytes(out, signature.data(), signature.size());
        });
    },
    [](void* ctx, const char* network, pwc_bytes transaction, pwc_result* out) {
        run("broadcast", out, [&] {
            std::string txid = backend(ctx).broadcast(network, bytes(transaction));
            pwc_result_txid(out, txid.c_str());
        });
    },
    [](void* ctx) { delete static_cast<std::shared_ptr<WalletBackend>*>(ctx); },
};

}  // namespace

CBackend::CBackend(std::shared_ptr<WalletBackend> backend) : table_(TABLE) {
    table_.ctx = new std::shared_ptr<WalletBackend>(std::move(backend));
}

CBackend::~CBackend() {
    if (!given_) table_.release(table_.ctx);
}

}  // namespace detail
}  // namespace pwc::provider
