#include <gtest/gtest.h>

#include <cstdlib>
#include <filesystem>

#include "support/harness.hpp"

#ifndef _WIN32
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

#include <cstring>
#endif

namespace pwc::test {
namespace {

namespace fs = std::filesystem;

#ifndef _WIN32
unsigned mode(const std::string& path) {
    struct stat st {};
    if (::stat(path.c_str(), &st) != 0) throw std::runtime_error("stat " + path);
    return st.st_mode & 0777;
}

// A listening socket bound at `path` and closed again, which leaves the socket file behind.
void stale_socket(const std::string& path) {
    int fd = ::socket(AF_UNIX, SOCK_STREAM, 0);
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    std::memcpy(addr.sun_path, path.c_str(), path.size() + 1);
    ASSERT_EQ(0, ::bind(fd, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)));
    ASSERT_EQ(0, ::listen(fd, 1));
    ::close(fd);
}

TEST(LocalServerTest, EndpointDirectoryAndSocketPermissions) {
    TempDir tmp;
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), reject_all);
    auto server = LocalServer::start_in(provider, tmp / "run");
    EXPECT_EQ((tmp.path() / "run" / "pwc-provider.sock").string(), server.path());
    EXPECT_EQ(0700u, mode(tmp / "run"));
    EXPECT_EQ(0600u, mode(server.path()));
    server.close();
    server.close();
    EXPECT_FALSE(fs::exists(tmp.path() / "run" / "pwc-provider.sock")) << "socket removed by close";
}

TEST(LocalServerTest, EndpointErrors) {
    TempDir tmp;
    std::string open = tmp / "open";
    fs::create_directory(open);
    fs::permissions(open, fs::perms(0755));
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), reject_all);
    try {
        LocalServer::start_in(provider, open);
        FAIL() << "an unsafe directory was accepted";
    } catch (const EndpointError& e) {
        EXPECT_EQ(EndpointError::Kind::UnsafeDirectory, e.kind());
        EXPECT_EQ(open, e.path());
    }

    try {
        LocalServer::start_in(provider, tmp / std::string(120, 'd'));
        FAIL() << "a long path was accepted";
    } catch (const EndpointError& e) {
        EXPECT_EQ(EndpointError::Kind::PathTooLong, e.kind());
    }

    auto first = LocalServer::start_in(provider, tmp / "run", "other-id");
    try {
        LocalServer::start_in(provider, tmp / "run", "other-id");
        FAIL() << "a second instance was accepted";
    } catch (const EndpointError& e) {
        EXPECT_EQ(EndpointError::Kind::AlreadyRunning, e.kind());
        EXPECT_EQ(first.path(), e.path());
        EXPECT_NE(std::string(e.what()).find("another Provider instance"), std::string::npos) << e.what();
    }
    LocalClient still_served(first.path());
}

TEST(LocalServerTest, StaleSocketReplaced) {
    TempDir tmp;
    std::string dir = tmp / "run";
    fs::create_directory(dir);
    fs::permissions(dir, fs::perms(0700));
    std::string socket = (fs::path(dir) / "pwc-provider.sock").string();
    stale_socket(socket);
    ASSERT_TRUE(fs::exists(socket));
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), reject_all);
    auto server = LocalServer::start_in(provider, dir);
    LocalClient client(server.path());
    EXPECT_EQ("pwc-provider", client.hello()["provider_id"]);
}

TEST(LocalServerTest, DefaultDirectoryIsUnderTheUsersDirectories) {
    auto dir = LocalServer::default_directory();
    ASSERT_TRUE(dir.has_value());
    fs::path home = std::getenv("HOME");
#ifdef __APPLE__
    EXPECT_EQ((home / "Library" / "Application Support" / "PWC" / "run").string(), *dir);
#else
    const char* runtime = std::getenv("XDG_RUNTIME_DIR");
    bool under_runtime = runtime && fs::path(*dir) == fs::path(runtime) / "pwc";
    EXPECT_TRUE(under_runtime || *dir == (home / ".pwc" / "run").string()) << *dir;
#endif
    EXPECT_STREQ("pwc-provider", PROVIDER_ID);
}
#endif

TEST(LocalServerTest, DefaultEndpointOfThePlatform) {
    // Short: the macOS default directory is long and socket paths are limited to 104 bytes there.
    std::string id = "t-" + random_suffix().substr(0, 12);
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), reject_all);
    auto server = LocalServer::start(provider, id);
    if (WINDOWS) {
        EXPECT_EQ(0u, server.path().rfind("\\\\.\\pipe\\pwc-S-1-", 0)) << server.path();
        EXPECT_EQ(server.path().size() - id.size() - 1, server.path().rfind("-" + id)) << server.path();
    } else {
        EXPECT_EQ((fs::path(*LocalServer::default_directory()) / (id + ".sock")).string(), server.path());
    }
    LocalClient client(server.path());
    EXPECT_EQ(id, client.hello()["provider_id"]);
}

#ifdef _WIN32
TEST(LocalServerTest, WindowsEndpoint) {
    EXPECT_FALSE(LocalServer::default_directory().has_value());
    std::string id = "pwc-test-" + random_suffix();
    auto memory = MemoryBackend::demo();
    auto provider = Provider::create(memory, Config::defaults(), reject_all);
    auto server = LocalServer::start(provider, id);
    try {
        LocalServer::start(provider, id);
        FAIL() << "a second instance was accepted";
    } catch (const EndpointError& e) {
        EXPECT_EQ(EndpointError::Kind::AlreadyRunning, e.kind());
        EXPECT_EQ(server.path(), e.path());
    }
}
#endif

TEST(LocalServerTest, ConnectionsOutliveTheServerAndTheProviderHandle) {
    TempDir tmp;
    auto memory = MemoryBackend::demo();
    auto prompts = std::make_shared<PromptQueue>();
    std::unique_ptr<LocalClient> client;
    {
        auto provider = Provider::create(memory, Config::defaults(), PromptQueue::into(prompts));
        auto server = start_server(provider, tmp);
        client = std::make_unique<LocalClient>(server.path());
        client->hello();
    }
    auto id = client->send_request("local.pair", {{"client_name", "App"}, {"pairing_code", "111111"}});
    auto prompt = std::dynamic_pointer_cast<PairingPrompt>(prompts->poll(std::chrono::seconds(5)));
    ASSERT_TRUE(prompt);
    prompt->approve();
    EXPECT_TRUE(client->response(id).contains("result"));
}

}  // namespace
}  // namespace pwc::test
