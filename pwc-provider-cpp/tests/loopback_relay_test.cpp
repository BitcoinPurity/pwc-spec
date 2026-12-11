#include <gtest/gtest.h>

#include <regex>

#include "support/harness.hpp"

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

namespace pwc::test {
namespace {

bool can_connect(std::uint16_t port) {
#ifdef _WIN32
    WSADATA wsa;
    WSAStartup(MAKEWORD(2, 2), &wsa);
    SOCKET s = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
#else
    int s = ::socket(AF_INET, SOCK_STREAM, 0);
#endif
    sockaddr_in addr{};
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    bool ok = ::connect(s, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == 0;
#ifdef _WIN32
    closesocket(s);
#else
    ::close(s);
#endif
    return ok;
}

std::uint16_t port_of(const std::string& url) {
    return static_cast<std::uint16_t>(std::stoi(url.substr(url.rfind(':') + 1)));
}

TEST(LoopbackRelayTest, ListensOn127001UntilClosed) {
    auto relay = LoopbackRelay::start(0);
    std::string url = relay.url();
    EXPECT_TRUE(std::regex_match(url, std::regex("ws://127\\.0\\.0\\.1:[0-9]+"))) << url;
    std::uint16_t port = port_of(url);
    EXPECT_TRUE(can_connect(port));
    relay.close();
    relay.close();
    EXPECT_EQ(url, relay.url());
    EXPECT_FALSE(can_connect(port));
}

TEST(LoopbackRelayTest, ATakenPortThrowsEndpointError) {
    auto relay = LoopbackRelay::start(0);
    std::uint16_t port = port_of(relay.url());
    try {
        LoopbackRelay::start(port);
        FAIL() << "a taken port was accepted";
    } catch (const EndpointError& e) {
        EXPECT_EQ(EndpointError::Kind::Io, e.kind());
        EXPECT_EQ("", e.path());
        EXPECT_NE(std::string(e.what()).find(std::to_string(port)), std::string::npos) << e.what();
    }
}

TEST(LoopbackRelayTest, DefaultPort) { EXPECT_EQ(27180, LoopbackRelay::DEFAULT_PORT); }

}  // namespace
}  // namespace pwc::test
