// SHA-256 (FIPS 180-4) and HMAC-SHA256 (RFC 2104) for the LOCAL authentication proofs of the tests.
#pragma once

#include <array>
#include <cstdint>
#include <string>

#include "pwc/provider.hpp"

namespace pwc::test {

std::array<std::uint8_t, 32> sha256(const provider::Bytes& data);
provider::Bytes hmac_sha256(const provider::Bytes& key, const provider::Bytes& data);

std::string to_hex(const provider::Bytes& bytes);
provider::Bytes from_hex(const std::string& hex);

}  // namespace pwc::test
