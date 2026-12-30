#define BBCVI_RUNTIME
#include "bbcvi_asi.h"
#include "asi.h"
#include "ostim_wash.h"
#include <Windows.h>
#include <chrono>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

namespace {
struct Pending {
    void *module{};
    BbcviMain entries[16]{};
    unsigned count{};
};

struct Task {
    void *module{};
    BbcviMain main{};
    std::string name;
    void *fiber{}, *parent{};
    uint64_t now{}, due{};
    bool finished{}, warned{};
    // What it took lately, for the log.
    float spent{}, most{};
    uint32_t turns{};
    uint64_t counted{};
    const BbcviApi *api{};
    // Each suspended script owns a separate builder and return area.
    uint64_t hash{};
    uint64_t args[BBCVI_MAX_ARGS]{};
    uint32_t flags{}, count{};
    int32_t status{BBCVI_BAD_ARGUMENT};
    bool building{};
    BbcviResult result{};
    bool ostim{};
    hook::asi::Wash wash{};
};
bool wash_switch() {
    char on[4]{};
    return GetEnvironmentVariableA("__TOJI_OSTIM_NOWASH", on, sizeof on) == 1 && on[0] == '1';
}
// Every ten seconds, and only of a script that takes long.
constexpr uint64_t COUNT_MS = 10000;
constexpr float LONG_MS = 1.5f;
void count(Task &t, float ms, uint64_t now) {
    if (!t.turns) t.counted = now;
    t.spent += ms;
    t.most = std::max(t.most, ms);
    ++t.turns;
    if (now - t.counted < COUNT_MS) return;
    const float mean = t.spent / static_cast<float>(t.turns);
    if (mean >= LONG_MS) {
        char line[200];
        std::snprintf(line, sizeof line, "Script of %s: %.1f ms on average, %.1f ms at most, %u turns in %.0f s",
                      t.name.c_str(), mean, t.most, t.turns, static_cast<double>(now - t.counted) / 1000.0);
        hook::log(line);
    }
    t.spent = t.most = 0;
    t.turns = 0;
}
thread_local Pending *pending = nullptr;
thread_local Task *current = nullptr;
std::vector<std::unique_ptr<Task>> tasks;

void WINAPI run(void *parameter) {
    auto &task = *static_cast<Task *>(parameter);
    try {
        task.main();
    } catch (...) {
        hook::log(("Exception in " + task.name).c_str());
    }
    task.finished = true;
    // Returning from a fiber entry would terminate the caller's OS thread.
    SwitchToFiber(task.parent);
}

void begin(uint64_t id, uint32_t flags) {
    if (!current) return;
    current->hash = id;
    current->count = 0;
    current->flags = flags;
    current->status = BBCVI_OK;
    current->building = true;
}
}

bool scriptRegister(void *module, BbcviMain fn) {
    // Called under the Windows loader lock. No allocation, I/O or game calls.
    if (!pending || !module || !fn || (pending->module && pending->module != module)) return false;
    for (unsigned i = 0; i < pending->count; ++i)
        if (pending->entries[i] == fn) return false;
    if (pending->count == std::size(pending->entries)) return false;
    pending->module = module;
    pending->entries[pending->count++] = fn;
    return true;
}

void scriptUnregister(void *module) {
    if (pending && pending->module == module) *pending = {};
    if (!current || current->module != module) return;
    for (auto &task : tasks) if (task->module == module) task->finished = true;
}

void scriptWait(uint32_t ms) {
    auto *task = current;
    if (!task || !hook::asi::running() || GetCurrentFiber() != task->fiber) return;
    task->due = task->now + ms;
    SwitchToFiber(task->parent);
}

const BbcviApi *bbcviGetApi() { return current ? current->api : nullptr; }
void nativeInit(uint64_t hash) { begin(hash, 0); }
void nativeInitRaw(uint64_t hash) { begin(hash, BBCVI_RAW); }

void nativePush64(uint64_t slot) {
    if (!current) return;
    if (!current->building || current->count >= BBCVI_MAX_ARGS) {
        current->status = BBCVI_BAD_ARGUMENT;
        return;
    }
    current->args[current->count++] = slot;
}

const uint64_t *nativeCall() {
    if (!current) return nullptr;
    auto &t = *current;
    if (!t.building) t.status = BBCVI_BAD_ARGUMENT;
    t.building = false;
    if (t.status != BBCVI_OK) return nullptr;
    if (t.ostim && t.wash.leaves_out(t.hash)) {
        static bool told;
        if (!told) {
            told = true;
            hook::log("OStimGTA does not wash those who are clean (a switch in its tab of TOJI)");
        }
        t.result = {};
        return t.result.words;
    }
    t.status = t.api->invoke(t.hash, t.args, t.count, t.flags, &t.result);
    if (t.ostim && t.hash == hook::asi::DIRT_LEVEL) {
        float level = -1.0f;
        if (t.status == BBCVI_OK) std::memcpy(&level, t.result.words, sizeof level);
        t.wash.answered(level, wash_switch());
    }
    return t.status == BBCVI_OK ? t.result.words : nullptr;
}

int32_t nativeLastError() { return current ? current->status : BBCVI_OUTSIDE_TICK; }

namespace hook::asi {
Cost record_time{};
namespace {
struct Request { void *module; BbcviMain entry; };
SRWLOCK queue_lock = SRWLOCK_INIT;
Request requests[2048];
size_t queued;
bool overflow;

// Never call the Windows loader or a plugin while holding queue_lock.
void drain() {
    Request local[std::size(requests)];
    AcquireSRWLockExclusive(&queue_lock);
    const size_t n = queued;
    const bool lost = overflow;
    if (n) std::memcpy(local, requests, n * sizeof(Request));
    queued = 0;
    overflow = false;
    ReleaseSRWLockExclusive(&queue_lock);
    if (lost) log("Too many pending Vice registrations");
    for (size_t i = 0; i < n; ++i) {
        const auto [module, entry] = local[i];
        bool duplicate = false;
        for (auto &t : tasks) if (t->module == module && !t->finished) {
            if (!entry) t->finished = true;
            else if (entry == t->main) duplicate = true;
        }
        if (!entry || duplicate) continue;
        wchar_t path[1024]{};
        HMODULE owner{};
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                reinterpret_cast<LPCWSTR>(entry), &owner) || owner != module ||
            !GetModuleFileNameW(owner, path, 1023)) {
            log("Invalid Vice registration owner");
            continue;
        }
        auto task = std::make_unique<Task>();
        task->module = module;
        task->main = entry;
        task->name = std::filesystem::path(path).filename().u8string();
        task->ostim = !_stricmp(task->name.c_str(), "OStimGTA.asi");
        log(("Scheduled Vice script from " + task->name).c_str());
        tasks.push_back(std::move(task));
    }
}
}
void schedule(void *module, BbcviMain entry) {
    if (!module) return;
    AcquireSRWLockExclusive(&queue_lock);
    if (queued < std::size(requests)) requests[queued++] = {module, entry};
    else overflow = true;
    ReleaseSRWLockExclusive(&queue_lock);
}

void discover(const std::filesystem::path &path) {
    const auto name = path.filename().u8string();
    Pending queue;
    HMODULE dll;
    {
        struct Registration {
            explicit Registration(Pending &q) { pending = &q; }
            ~Registration() { pending = nullptr; }
        } registration(queue);
        dll = LoadLibraryExW(path.c_str(), nullptr,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    }
    if (!dll) {
        const auto code = GetLastError();
        log(("ASI load failed for " + name + " (Windows error " + std::to_string(code) + ")").c_str());
        return;
    }
    if (!queue.count) {
        auto entry = reinterpret_cast<BbcviMain>(GetProcAddress(dll, "ScriptMain"));
        if (!entry) {
            log(("Missing VI ScriptMain or registration in " + name).c_str());
            return;
        }
        queue = {dll, {entry}, 1};
    }
    if (dll != queue.module) {
        log(("Registration module mismatch in " + name).c_str());
        return;
    }
    for (unsigned i = 0; i < queue.count; ++i) {
        auto task = std::make_unique<Task>();
        task->name = name;
        task->main = queue.entries[i];
        task->module = dll;
        tasks.push_back(std::move(task));
    }
    log(("Registered " + std::to_string(queue.count) + " ASI script(s) from " + name).c_str());
}

void dispatch(const BbcviApi *api, uint64_t now) {
    tasks.erase(std::remove_if(tasks.begin(),tasks.end(),[](const auto &t){return t->finished && !t->fiber;}),tasks.end());
    drain();
    void *parent = nullptr;
    struct Restore {
        bool converted = false;
        ~Restore() {
            if (converted && !ConvertFiberToThread()) log("Failed to restore thread after ASI dispatch");
        }
    } restore;
    for (auto &owner : tasks) {
        auto &t = *owner;
        if (!t.finished && now >= t.due) {
            if (!parent) {
                const bool needs_parent = !IsThreadAFiber();
                parent = needs_parent ? ConvertThreadToFiberEx(nullptr, FIBER_FLAG_FLOAT_SWITCH)
                                      : GetCurrentFiber();
                restore.converted = needs_parent && parent;
                if (!parent) {
                    log("Failed to prepare ASI scheduler");
                    return;
                }
            }
            // pump() serializes resumes. Always return to this frame's actual caller.
            if (!t.fiber) t.fiber = CreateFiberEx(0, 0, FIBER_FLAG_FLOAT_SWITCH, run, &t);
            if (!t.fiber) {
                log(("Failed to create ASI fiber for " + t.name).c_str());
                t.finished = true;
            } else {
                t.parent = parent;
                t.now = now;
                t.api = api;
                const auto started = std::chrono::steady_clock::now();
                current = &t;
                SwitchToFiber(t.fiber);
                current = nullptr;
                const auto elapsed=std::chrono::steady_clock::now()-started;
                count(t, std::chrono::duration<float, std::milli>(elapsed).count(), now);
                if (record_time) record_time(t.name.c_str(),std::chrono::duration<float,std::milli>(elapsed).count());
                if (!t.warned && elapsed > std::chrono::milliseconds(8)) {
                    t.warned = true;
                    log(("ASI took over 8 ms to yield in " + t.name).c_str());
                }
            }
        }
        if (t.finished && t.fiber) {
            DeleteFiber(t.fiber);
            t.fiber = nullptr;
        }
    }
}
}
