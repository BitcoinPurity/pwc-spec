// The demo program, run as a process. It is given --dir, which Windows does not have.
#include <gtest/gtest.h>

#ifndef _WIN32

#include <fstream>
#include <regex>
#include <sstream>
#include <thread>

#include "support/harness.hpp"
#include "support/peer.hpp"
#include "support/process.hpp"

namespace pwc::test {
namespace {

namespace fs = std::filesystem;

std::string read_file(const std::string& path) {
    std::ifstream in(path);
    std::stringstream s;
    s << in.rdbuf();
    return s.str();
}

bool contains(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

Process::Options quiet(bool pipe_stdin) {
    Process::Options o;
    o.pipe_stdin = pipe_stdin;
    o.discard_stdout = true;
    o.stderr_to = Process::Stderr::Discard;
    return o;
}

// Runs the LOCAL conformance runner of pwc-testkit/, which opens AF_UNIX sockets only, against the demo.
TEST(DemoTest, LocalRunnerReportsNoFailures) {
    TempDir tmp;
    std::string run = tmp / "run";
    Process demo({PWC_DEMO, "--dir", run, "--approve", "auto", "--approve-delay-ms", "300"}, quiet(false));
    std::string socket = (fs::path(run) / "pwc-provider.sock").string();
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    while (!fs::exists(socket)) {
        ASSERT_TRUE(std::chrono::steady_clock::now() < deadline && demo.alive()) << "Provider did not start";
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
    std::string report = tmp / "report.json";
    std::string runner = (fs::path(PWC_TESTKIT) / "local_runner.py").string();
    Process::Options merged;
    merged.stderr_to = Process::Stderr::ToStdout;
    Process r({PWC_PYTHON, runner, "--socket", socket, "--pair", "--allow-destructive", "--report", report}, merged);
    std::string output = r.read_all();
    ASSERT_EQ(0, r.wait()) << output;

    json results = json::parse(read_file(report))["results"];
    int passes = 0;
    for (const auto& result : results) {
        std::string outcome = result["outcome"];
        EXPECT_TRUE(outcome == "pass" || outcome == "manual") << result["id"] << "=" << outcome;
        passes += outcome == "pass";
    }
    EXPECT_EQ(16, passes) << output;
}

TEST(DemoTest, PairsFromAUriOnItsStandardInput) {
    TempDir tmp;
    Peer peer;
    Process demo({PWC_DEMO, "--dir", tmp / "run", "--approve", "auto", "--approve-delay-ms", "50", "--relay", peer.relay},
                 quiet(true));
    demo.write(peer.uri + "\n");
    EXPECT_TRUE(std::regex_match(peer.next()["sas"].get<std::string>(), std::regex("[0-9]{6}")));
    EXPECT_EQ(0u, peer.next()["session"]["client_id"].get<std::string>().rfind("cl-", 0));
    EXPECT_EQ(true, peer.next()["done"]);
}

TEST(DemoTest, ServesADelegatorThroughItsLoopbackRelay) {
    TempDir tmp;
    std::uint16_t port;
    {
        auto free = LoopbackRelay::start(0);
        port = static_cast<std::uint16_t>(std::stoi(free.url().substr(free.url().rfind(':') + 1)));
    }
    std::string log = tmp / "demo.log";
    Process::Options options = quiet(true);
    options.stderr_to = Process::Stderr::File;
    options.stderr_file = log;
    Process demo({PWC_DEMO, "--dir", tmp / "run", "--approve", "auto", "--approve-delay-ms", "50", "--delegation",
                  "--loopback-relay-port", std::to_string(port)},
                 options);
    std::string url = "ws://127.0.0.1:" + std::to_string(port);
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    while (!contains(read_file(log), "pwc-provider runs a loopback relay at " + url + "\n")) {
        ASSERT_TRUE(std::chrono::steady_clock::now() < deadline && demo.alive()) << read_file(log);
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
    {
        Peer peer({"--delegator", "--relay", url});
        demo.write(peer.uri + "\n");
        EXPECT_TRUE(std::regex_match(peer.next()["sas"].get<std::string>(), std::regex("[0-9]{6}")));
        EXPECT_EQ(0u, peer.next()["delegate"]["client_id"].get<std::string>().rfind("cl-", 0));
        EXPECT_EQ("completed", peer.next()["operation"]["state"]);
        EXPECT_EQ(true, peer.next()["done"]);
    }
    EXPECT_TRUE(contains(read_file(log), "https://shop.example")) << read_file(log);
}

TEST(DemoTest, StopsWhenThePortOfItsLoopbackRelayIsTaken) {
    TempDir tmp;
    auto taken = LoopbackRelay::start(0);
    std::string port = taken.url().substr(taken.url().rfind(':') + 1);
    Process::Options merged;
    merged.stderr_to = Process::Stderr::ToStdout;
    Process demo({PWC_DEMO, "--dir", tmp / "run", "--loopback-relay-port", port}, merged);
    std::string output = demo.read_all();
    auto status = demo.wait_for(std::chrono::seconds(20));
    ASSERT_TRUE(status.has_value());
    EXPECT_EQ(1, *status) << output;
    EXPECT_TRUE(contains(output, "cannot start the loopback relay on port " + port)) << output;
}

TEST(DemoTest, StopsOnSigtermAndRemovesItsSocket) {
    TempDir tmp;
    std::string run = tmp / "run";
    Process demo({PWC_DEMO, "--dir", run}, quiet(true));
    std::string socket = (fs::path(run) / "pwc-provider.sock").string();
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    while (!fs::exists(socket)) {
        ASSERT_TRUE(std::chrono::steady_clock::now() < deadline && demo.alive()) << "Provider did not start";
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
    demo.terminate();
    auto status = demo.wait_for(std::chrono::seconds(20));
    ASSERT_TRUE(status.has_value());
    EXPECT_EQ(0, *status);
    EXPECT_FALSE(fs::exists(socket));
}

TEST(DemoTest, UsageErrors) {
    for (const std::vector<std::string>& args :
         {std::vector<std::string>{"--approve", "maybe"}, {"--dir"}, {"--loopback-relay-port", "70000"}, {"--what"}}) {
        std::vector<std::string> argv{PWC_DEMO};
        argv.insert(argv.end(), args.begin(), args.end());
        Process::Options merged;
        merged.stderr_to = Process::Stderr::ToStdout;
        Process demo(argv, merged);
        std::string output = demo.read_all();
        EXPECT_EQ(2, demo.wait()) << output;
        EXPECT_EQ(0u, output.rfind("usage: pwc-provider-cpp-demo [--dir DIR]", 0)) << output;
    }
}

}  // namespace
}  // namespace pwc::test

#endif
