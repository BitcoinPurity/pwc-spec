// The callback tables through which the library calls C++ code.
#pragma once

#include "pwc/provider.hpp"
#include "pwc_provider.h"

namespace pwc::provider::detail {

// A pwc_backend that calls a C++ backend. Until given() is called, destroying it releases the backend.
class CBackend {
public:
    explicit CBackend(std::shared_ptr<WalletBackend> backend);
    ~CBackend();
    CBackend(const CBackend&) = delete;
    CBackend& operator=(const CBackend&) = delete;
    const pwc_backend* table() const { return &table_; }
    // The library owns the backend from now on.
    void given() { given_ = true; }

private:
    pwc_backend table_;
    bool given_ = false;
};

// A pwc_prompt_handler that hands each prompt to a PromptHandler. Until given() is called, destroying it releases
// the handler.
class CPromptHandler {
public:
    explicit CPromptHandler(PromptHandler handler);
    ~CPromptHandler();
    CPromptHandler(const CPromptHandler&) = delete;
    CPromptHandler& operator=(const CPromptHandler&) = delete;
    const pwc_prompt_handler* table() const { return &table_; }
    void given() { given_ = true; }

private:
    pwc_prompt_handler table_;
    bool given_ = false;
};

}  // namespace pwc::provider::detail
