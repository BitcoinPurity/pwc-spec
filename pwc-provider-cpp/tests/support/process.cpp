#include "support/process.hpp"

#include <stdexcept>
#include <thread>

#ifdef _WIN32
#include <windows.h>
#else
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>

#include <cerrno>
#include <cstring>

extern char** environ;
#endif

namespace pwc::test {

#ifdef _WIN32

namespace {

std::wstring widen(const std::string& s) {
    int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
    std::wstring w(n, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), static_cast<int>(s.size()), w.data(), n);
    return w;
}

// The quoting that CommandLineToArgvW undoes.
std::wstring quote(const std::wstring& arg) {
    if (!arg.empty() && arg.find_first_of(L" \t\"") == std::wstring::npos) return arg;
    std::wstring out = L"\"";
    std::size_t backslashes = 0;
    for (wchar_t c : arg) {
        if (c == L'\\') {
            ++backslashes;
            continue;
        }
        out.append(c == L'"' ? backslashes * 2 + 1 : backslashes, L'\\');
        backslashes = 0;
        out += c;
    }
    out.append(backslashes * 2, L'\\');
    return out + L"\"";
}

}  // namespace

Process::Process(const std::vector<std::string>& argv, const Options& options) {
    if (options.stderr_to != Stderr::Inherit) throw std::invalid_argument("Windows: standard error is inherited");
    SECURITY_ATTRIBUTES inherit{sizeof(SECURITY_ATTRIBUTES), nullptr, TRUE};
    HANDLE out_read, out_write, in_read = nullptr, in_write = nullptr;
    if (!CreatePipe(&out_read, &out_write, &inherit, 0)) throw std::runtime_error("CreatePipe failed");
    SetHandleInformation(out_read, HANDLE_FLAG_INHERIT, 0);
    if (options.pipe_stdin) {
        if (!CreatePipe(&in_read, &in_write, &inherit, 0)) throw std::runtime_error("CreatePipe failed");
        SetHandleInformation(in_write, HANDLE_FLAG_INHERIT, 0);
    } else {
        in_read = CreateFileW(L"NUL", GENERIC_READ, 0, &inherit, OPEN_EXISTING, 0, nullptr);
    }
    HANDLE err = nullptr;
    DuplicateHandle(GetCurrentProcess(), GetStdHandle(STD_ERROR_HANDLE), GetCurrentProcess(), &err, 0, TRUE,
                    DUPLICATE_SAME_ACCESS);

    std::wstring command;
    for (const auto& a : argv) command += (command.empty() ? L"" : L" ") + quote(widen(a));
    STARTUPINFOW si{};
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in_read;
    si.hStdOutput = out_write;
    si.hStdError = err;
    PROCESS_INFORMATION pi{};
    BOOL ok = CreateProcessW(nullptr, command.data(), nullptr, nullptr, TRUE, 0, nullptr, nullptr, &si, &pi);
    DWORD error = GetLastError();
    CloseHandle(out_write);
    CloseHandle(in_read);
    if (err) CloseHandle(err);
    if (!ok) {
        CloseHandle(out_read);
        if (in_write) CloseHandle(in_write);
        throw std::runtime_error("cannot start " + argv[0] + ": error " + std::to_string(error));
    }
    CloseHandle(pi.hThread);
    process_ = pi.hProcess;
    stdout_ = out_read;
    stdin_ = in_write;
}

Process::~Process() {
    terminate();
    wait();
    close_stdin();
    CloseHandle(static_cast<HANDLE>(stdout_));
    CloseHandle(static_cast<HANDLE>(process_));
}

std::optional<std::string> Process::read_line() {
    for (;;) {
        auto nl = buffer_.find('\n');
        if (nl != std::string::npos) {
            std::string line = buffer_.substr(0, nl);
            buffer_.erase(0, nl + 1);
            if (!line.empty() && line.back() == '\r') line.pop_back();
            return line;
        }
        char chunk[4096];
        DWORD n = 0;
        if (!ReadFile(static_cast<HANDLE>(stdout_), chunk, sizeof(chunk), &n, nullptr) || n == 0) {
            if (buffer_.empty()) return std::nullopt;
            std::string line;
            line.swap(buffer_);
            return line;
        }
        buffer_.append(chunk, n);
    }
}

std::string Process::read_all() {
    std::string all;
    all.swap(buffer_);
    char chunk[4096];
    DWORD n = 0;
    while (ReadFile(static_cast<HANDLE>(stdout_), chunk, sizeof(chunk), &n, nullptr) && n > 0) all.append(chunk, n);
    return all;
}

void Process::write(const std::string& data) {
    DWORD n = 0;
    if (!WriteFile(static_cast<HANDLE>(stdin_), data.data(), static_cast<DWORD>(data.size()), &n, nullptr)) {
        throw std::runtime_error("write to the child failed");
    }
}

void Process::close_stdin() {
    if (stdin_) CloseHandle(static_cast<HANDLE>(stdin_));
    stdin_ = nullptr;
}

bool Process::alive() { return !status_ && WaitForSingleObject(static_cast<HANDLE>(process_), 0) == WAIT_TIMEOUT; }

void Process::terminate() {
    if (alive()) TerminateProcess(static_cast<HANDLE>(process_), 143);
}

std::optional<int> Process::wait_for(std::chrono::milliseconds timeout) {
    if (status_) return status_;
    if (WaitForSingleObject(static_cast<HANDLE>(process_), static_cast<DWORD>(timeout.count())) != WAIT_OBJECT_0) {
        return std::nullopt;
    }
    DWORD code = 0;
    GetExitCodeProcess(static_cast<HANDLE>(process_), &code);
    status_ = static_cast<int>(code);
    return status_;
}

int Process::wait() {
    WaitForSingleObject(static_cast<HANDLE>(process_), INFINITE);
    return *wait_for(std::chrono::milliseconds(0));
}

#else

namespace {

void check(int rc, const char* what) {
    if (rc != 0) throw std::runtime_error(std::string(what) + ": " + std::strerror(rc));
}

}  // namespace

Process::Process(const std::vector<std::string>& argv, const Options& options) {
    int out[2];
    int in[2] = {-1, -1};
    if (::pipe(out) != 0) throw std::runtime_error(std::string("pipe: ") + std::strerror(errno));
    if (options.pipe_stdin && ::pipe(in) != 0) throw std::runtime_error(std::string("pipe: ") + std::strerror(errno));
    ::fcntl(out[0], F_SETFD, FD_CLOEXEC);
    if (in[1] >= 0) ::fcntl(in[1], F_SETFD, FD_CLOEXEC);

    posix_spawn_file_actions_t actions;
    check(posix_spawn_file_actions_init(&actions), "posix_spawn_file_actions_init");
    if (in[0] >= 0) {
        posix_spawn_file_actions_adddup2(&actions, in[0], 0);
    } else {
        posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0);
    }
    if (options.discard_stdout) {
        posix_spawn_file_actions_addopen(&actions, 1, "/dev/null", O_WRONLY, 0);
    } else {
        posix_spawn_file_actions_adddup2(&actions, out[1], 1);
    }
    switch (options.stderr_to) {
        case Stderr::Inherit:
            break;
        case Stderr::ToStdout:
            posix_spawn_file_actions_adddup2(&actions, out[1], 2);
            break;
        case Stderr::Discard:
            posix_spawn_file_actions_addopen(&actions, 2, "/dev/null", O_WRONLY, 0);
            break;
        case Stderr::File:
            posix_spawn_file_actions_addopen(&actions, 2, options.stderr_file.c_str(), O_WRONLY | O_CREAT | O_TRUNC,
                                             0600);
            break;
    }
    std::vector<char*> args;
    for (const auto& a : argv) args.push_back(const_cast<char*>(a.c_str()));
    args.push_back(nullptr);
    pid_t pid;
    int rc = posix_spawnp(&pid, args[0], &actions, nullptr, args.data(), environ);
    posix_spawn_file_actions_destroy(&actions);
    ::close(out[1]);
    if (in[0] >= 0) ::close(in[0]);
    if (rc != 0) {
        ::close(out[0]);
        if (in[1] >= 0) ::close(in[1]);
        throw std::runtime_error("cannot start " + argv[0] + ": " + std::strerror(rc));
    }
    pid_ = pid;
    stdout_ = out[0];
    stdin_ = in[1];
}

Process::~Process() {
    terminate();
    wait();
    close_stdin();
    ::close(stdout_);
}

std::optional<std::string> Process::read_line() {
    for (;;) {
        auto nl = buffer_.find('\n');
        if (nl != std::string::npos) {
            std::string line = buffer_.substr(0, nl);
            buffer_.erase(0, nl + 1);
            return line;
        }
        char chunk[4096];
        ssize_t n = ::read(stdout_, chunk, sizeof(chunk));
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) {
            if (buffer_.empty()) return std::nullopt;
            std::string line;
            line.swap(buffer_);
            return line;
        }
        buffer_.append(chunk, static_cast<std::size_t>(n));
    }
}

std::string Process::read_all() {
    std::string all;
    all.swap(buffer_);
    char chunk[4096];
    for (;;) {
        ssize_t n = ::read(stdout_, chunk, sizeof(chunk));
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return all;
        all.append(chunk, static_cast<std::size_t>(n));
    }
}

void Process::write(const std::string& data) {
    std::size_t off = 0;
    while (off < data.size()) {
        ssize_t n = ::write(stdin_, data.data() + off, data.size() - off);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) throw std::runtime_error(std::string("write to the child failed: ") + std::strerror(errno));
        off += static_cast<std::size_t>(n);
    }
}

void Process::close_stdin() {
    if (stdin_ >= 0) ::close(stdin_);
    stdin_ = -1;
}

std::optional<int> Process::wait_for(std::chrono::milliseconds timeout) {
    auto deadline = std::chrono::steady_clock::now() + timeout;
    while (!status_) {
        int status = 0;
        pid_t r = ::waitpid(pid_, &status, WNOHANG);
        if (r == pid_) {
            status_ = WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
            break;
        }
        if (std::chrono::steady_clock::now() >= deadline) return std::nullopt;
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    return status_;
}

bool Process::alive() { return !wait_for(std::chrono::milliseconds(0)); }

void Process::terminate() {
    if (alive()) ::kill(pid_, SIGTERM);
}

int Process::wait() { return *wait_for(std::chrono::hours(24)); }

#endif

}  // namespace pwc::test
