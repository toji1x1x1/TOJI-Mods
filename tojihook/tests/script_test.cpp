// What the title keeps per script is set and taken away without a current script; all else keeps it.
#include "runtime.cpp"
#include <cstdio>

extern "C" unsigned long _tls_index;
thread_local char room[0x3000];
static void *seen;
static void **slot() {
    auto *blocks = reinterpret_cast<char **>(__readgsqword(0x58));
    return reinterpret_cast<void **>(blocks[_tls_index] + 0x1478);
}
static void probe(hook::Context *) { seen = *slot(); }

int main() {
    room[1] = 1;
    auto *mine = reinterpret_cast<void *>(uintptr_t(0x1234));
    auto *before = *slot();
    *slot() = mine;
    int bad = 0;
    auto call = [&](uint64_t id, uint32_t tls, void *expected) {
        hook::title_tls = tls;
        seen = reinterpret_cast<void *>(uintptr_t(1));
        {
            const hook::NoScript shared(id);
            probe(nullptr);
        }
        const bool ok = seen == expected && *slot() == mine;
        std::printf("%016llx %s\n", static_cast<unsigned long long>(id), ok ? "ok" : "WRONG");
        bad += !ok;
    };
    for (uint64_t id : {0x294E68AB82610485ull, 0xF6BAC47309907DF6ull, 0x3BD903475A3C78C9ull}) {
        call(id, _tls_index, nullptr);
        call(id, UINT32_MAX, mine);
    }
    call(0x1234567890ABCDEFull, _tls_index, mine);
    *slot() = before;
    return bad;
}
