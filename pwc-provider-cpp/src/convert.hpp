// Conversions between the C views of pwc_provider.h and the C++ values of pwc/provider.hpp.
#pragma once

#include <memory>
#include <set>
#include <string>
#include <vector>

#include "pwc/provider.hpp"
#include "pwc_provider.h"

namespace pwc::provider::detail {

// Throws the exception of the calling thread's last failure unless `status` is PWC_OK.
void check(pwc_status status);

// The C value of an enumeration of pwc/provider.hpp, whose values are in the order of pwc_provider.h.
template <class E>
std::int32_t c_enum(E e) {
    return static_cast<std::int32_t>(e);
}

// Durations below zero are refused.
std::uint64_t millis(std::chrono::milliseconds d, const char* name);
std::int64_t millis(Timestamp t);
Timestamp timestamp(std::int64_t ms);

std::string str(const char* s);
std::optional<std::string> opt_str(const char* s);
std::vector<std::string> strings(pwc_strings s);
Bytes bytes(const std::uint8_t* data, std::size_t len);
Bytes bytes(pwc_bytes b);
std::vector<std::uint32_t> u32s(pwc_u32s s);
std::vector<OutPoint> outpoints(pwc_outpoints o);
std::set<OutPoint> outpoint_set(pwc_outpoints o);

WalletInfo wallet_info(const pwc_wallet_info& w);
AccountInfo account_info(const pwc_account_info& a);
Balance balance(const pwc_balance& b);
AddressRecord address_record(const pwc_address_record& r);
Utxo utxo(const pwc_utxo& u);
TransactionRecord transaction_record(const pwc_transaction_record& r);
TxOut txout(const pwc_txout& t);
CreateRequest create_request(const pwc_create_request& r);
CreatedPsbt created_psbt(const pwc_created_psbt& c);
SignedPsbt signed_psbt(const pwc_signed_psbt& s);
PeerInfo peer_info(const pwc_peer_info& p);
std::optional<RemotePeer> remote_peer(const pwc_remote_peer* p);
std::optional<GrantConstraints> constraints(const pwc_grant_constraints* c);
Requester requester(const pwc_requester& r);
PairedClient paired_client(const pwc_paired_client& c);

template <class T, class C, class F>
std::vector<T> items(const C* p, std::size_t len, F f) {
    std::vector<T> out;
    out.reserve(len);
    for (std::size_t i = 0; i < len; ++i) out.push_back(f(p[i]));
    return out;
}

// C views of C++ values. They point into those values and into storage of this object: both must outlive them.
class Views {
public:
    pwc_strings strings(const std::vector<std::string>& v);
    pwc_bytes bytes(const Bytes& b);
    pwc_u32s u32s(const std::vector<std::uint32_t>& v);
    pwc_outpoint outpoint(const OutPoint& o);
    template <class C>
    pwc_outpoints outpoints(const C& items) {
        std::vector<pwc_outpoint> v;
        for (const OutPoint& o : items) v.push_back(outpoint(o));
        auto* p = keep(std::move(v));
        return {p->data(), p->size()};
    }
    pwc_txout txout(const TxOut& t);
    const pwc_grant_constraints* constraints(const std::optional<GrantConstraints>& c);

    pwc_wallet_info wallet_info(const WalletInfo& w);
    pwc_account_info account_info(const AccountInfo& a);
    pwc_balance balance(const Balance& b);
    pwc_address_record address_record(const AddressRecord& r);
    pwc_utxo utxo(const Utxo& u);
    pwc_transaction_record transaction_record(const TransactionRecord& r);
    pwc_create_request create_request(const CreateRequest& r);
    pwc_created_psbt created_psbt(const CreatedPsbt& c);
    pwc_signed_psbt signed_psbt(const SignedPsbt& s);

    template <class T>
    T* keep(T value) {
        auto p = std::make_shared<T>(std::move(value));
        store_.push_back(p);
        return p.get();
    }

private:
    std::vector<std::shared_ptr<void>> store_;
};

}  // namespace pwc::provider::detail
