// A child process for tests, with its standard output read through a pipe.
#pragma once

#include <chrono>
#include <optional>
#include <string>
#include <vector>

namespace pwc::test {

class Process {
public:
    // Where the child's standard error goes. Windows has Inherit only.
    enum class Stderr { Inherit, ToStdout, Discard, File };
    struct Options {
        bool pipe_stdin = false;
        bool discard_stdout = false;
        Stderr stderr_to = Stderr::Inherit;
        std::string stderr_file;
    };

    Process(const std::vector<std::string>& argv, const Options& options);
    ~Process();
    Process(const Process&) = delete;
    Process& operator=(const Process&) = delete;

    // A line of standard output without its end, or empty at the end of the stream.
    std::optional<std::string> read_line();
    std::string read_all();
    void write(const std::string& data);
    void close_stdin();
    bool alive();
    // SIGTERM, or TerminateProcess on Windows.
    void terminate();
    // The exit status; a signal gives 128 + its number.
    int wait();
    std::optional<int> wait_for(std::chrono::milliseconds timeout);

private:
    std::string buffer_;
    std::optional<int> status_;
#ifdef _WIN32
    void* process_ = nullptr;
    void* stdin_ = nullptr;
    void* stdout_ = nullptr;
#else
    int pid_ = -1;
    int stdin_ = -1;
    int stdout_ = -1;
#endif
};

}  // namespace pwc::test
