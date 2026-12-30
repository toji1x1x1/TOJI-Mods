// The native bridge, part of TOJI.dll (it was zz_bbc_native_bridge.dll).
//
// Native Rendering of Tequila loads the DLLs in mods\ but never calls their
// `bbc_mod_init(base, tls)`. In Classic the BBC xinput1_4.dll does that.
//
// While Tequila loads this DLL, it puts a jump at the game's own entry point.
// Tequila goes there last, on the startup thread, once every mod is loaded and
// its own hooks are in. The jump lands in `bridge_run`, which puts the entry's
// bytes back, starts the mods (those inside this DLL, and the other DLLs by their
// `bbc_mod_init`) and lets the game begin. No Tequila file is changed.
//
// Tequila 1.0 and later call `bbc_mod_init` themselves, a moment earlier and before VISE is waited for. While
// the jump is still to come, those calls do nothing (`toji_bridge_waits`): everything begins here, in this order.
//
// The order is DEFAULT_ORDER below. A file mods\toji-native-init.txt replaces it:
// a mod it does not name is not started.
//
// It stays inactive in any program that is not Tequila's native one (Classic
// included), and when a Tequila library that reads the same list is present.
#include <windows.h>
#include <stdint.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#define LIST_NAME L"toji-native-init.txt"
#define LOG_NAME L"toji-native-bridge.log"
#define CORE_NAME L"TOJI.dll"

extern "C" void bridge_entry();
extern "C" uintptr_t bridge_run();
// In payload\src\parts.rs: the mods inside this DLL.
extern "C" void toji_begin_core(uintptr_t base, uint32_t tls);
extern "C" int toji_begin_part(const wchar_t *name, uintptr_t base, uint32_t tls);

static const wchar_t *const DEFAULT_ORDER[] = {
    CORE_NAME,           L"TOJIHook.dll",  L"car_wardrobe.dll", L"lucia_emotes.dll",
    L"vi_body.dll",    L"zz_BBCVIFrame.dll",
};

static const int MAX_MODS = 64;
static const int MAX_NAME = 128;
static const size_t PATCH = 14;

static HMODULE g_self;
static wchar_t g_mods[MAX_PATH]; // ...\mods
static wchar_t g_root[MAX_PATH]; // the folder with tequila.exe
static uintptr_t g_base;
static uint32_t g_tls;
static uint8_t *g_entry;
static uint8_t g_original[PATCH];
static uint8_t g_jump[PATCH];
static void *g_fallback;
static volatile LONG g_ran;
static bool g_called; // Tequila calls every `bbc_mod_init` itself

// ---------------------------------------------------------------- the log

static void say(const wchar_t *format, ...)
{
    wchar_t text[1024];
    va_list args;
    va_start(args, format);
    _vsnwprintf_s(text, _TRUNCATE, format, args);
    va_end(args);
    SYSTEMTIME t;
    GetLocalTime(&t);
    wchar_t line[1100];
    _snwprintf_s(line, _TRUNCATE, L"%02u:%02u:%02u.%03u %ls\r\n", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds, text);
    char bytes[3400];
    int n = WideCharToMultiByte(CP_UTF8, 0, line, -1, bytes, sizeof bytes, nullptr, nullptr);
    if (n <= 1)
        return;
    wchar_t path[MAX_PATH + 40];
    if (_snwprintf_s(path, _TRUNCATE, L"%ls\\" LOG_NAME, g_mods) < 0)
        return;
    // (Opened for each line: what was written stays there if a mod crashes.)
    HANDLE file = CreateFileW(path, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE)
        return;
    DWORD written;
    WriteFile(file, bytes, (DWORD)(n - 1), &written, nullptr);
    CloseHandle(file);
}

// ---------------------------------------------------------------- the program

static const IMAGE_NT_HEADERS64 *headers(uintptr_t base)
{
    auto dos = (const IMAGE_DOS_HEADER *)base;
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 0x800)
        return nullptr;
    auto nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC)
        return nullptr;
    return nt;
}

// What Tequila keeps at the start of `.pcdata` (tequila-pc/src/system/program.rs, `Kept`).
#pragma pack(push, 1)
struct Kept
{
    char magic[8];
    uint8_t hash[32];
    uint64_t image_base;
    uint32_t size_of_image;
    uint32_t entry;
    uint32_t imports;
    uint32_t sections;
};
#pragma pack(pop)

// The game's own entry, or null with the reason in `why`.
static uint8_t *find_entry(uintptr_t base, const wchar_t **why)
{
    auto nt = headers(base);
    if (!nt)
    {
        *why = L"the program's header cannot be read";
        return nullptr;
    }
    const IMAGE_SECTION_HEADER *section = IMAGE_FIRST_SECTION(nt), *data = nullptr;
    const unsigned count = nt->FileHeader.NumberOfSections;
    for (unsigned i = 0; i < count; i++)
        if (memcmp(section[i].Name, ".pcdata", 8) == 0)
            data = &section[i];
    if (!data || data->Misc.VirtualSize < sizeof(Kept))
    {
        *why = L"this is not Tequila's native program (Classic?)";
        return nullptr;
    }
    auto kept = (const Kept *)(base + data->VirtualAddress);
    if (memcmp(kept->magic, "HUSTLER2", 8) != 0 || kept->sections + 2 != count)
    {
        *why = L"Tequila's native program has another format";
        return nullptr;
    }
    bool code = false;
    for (unsigned i = 0; i < count; i++)
        code |= (section[i].Characteristics & IMAGE_SCN_MEM_EXECUTE) != 0 && kept->entry >= section[i].VirtualAddress &&
                (uint64_t)kept->entry + 32 <= (uint64_t)section[i].VirtualAddress + section[i].Misc.VirtualSize;
    if (!code)
    {
        *why = L"the kept entry is not in the program's code";
        return nullptr;
    }
    // sub rsp,28h / call cookie / add rsp,28h / jmp main: how Microsoft's compiler begins every program.
    auto entry = (uint8_t *)(base + kept->entry);
    static const uint8_t first[5] = {0x48, 0x83, 0xEC, 0x28, 0xE8}, second[5] = {0x48, 0x83, 0xC4, 0x28, 0xE9};
    if (memcmp(entry, first, 5) != 0 || memcmp(entry + 9, second, 5) != 0)
    {
        *why = L"the game's entry does not begin as expected (changed by something else?)";
        return nullptr;
    }
    return entry;
}

static uint32_t tls_index(uintptr_t base)
{
    auto nt = headers(base);
    auto &dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS];
    if (!dir.VirtualAddress || dir.Size < sizeof(IMAGE_TLS_DIRECTORY64))
        return 0;
    // (Windows has relocated the addresses in it.)
    auto tls = (const IMAGE_TLS_DIRECTORY64 *)(base + dir.VirtualAddress);
    return tls->AddressOfIndex ? *(const uint32_t *)tls->AddressOfIndex : 0;
}

// Whether a loaded Tequila library reads the same list: then it calls the mods, and twice would be wrong.
static bool tequila_does_it()
{
    HMODULE library = GetModuleHandleW(L"tequila_native.dll");
    auto nt = library ? headers((uintptr_t)library) : nullptr;
    if (!nt)
        return false;
    // (Made here, so that this DLL's own copy is not what is found.)
    static const char wanted[] = "bbc-native-init.txt";
    const size_t length = sizeof wanted - 1;
    auto section = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++)
    {
        if (memcmp(section[i].Name, ".rdata", 7) != 0 && memcmp(section[i].Name, ".text", 6) != 0)
            continue;
        auto at = (const char *)library + section[i].VirtualAddress;
        auto end = at + section[i].Misc.VirtualSize;
        while (at + length <= end && (at = (const char *)memchr(at, wanted[0], (size_t)(end - at) - length + 1)) != nullptr)
        {
            if (memcmp(at, wanted, length) == 0)
                return true;
            at++;
        }
    }
    return false;
}

static bool write_code(uint8_t *at, const uint8_t *bytes, size_t length)
{
    DWORD old, ignored;
    if (!VirtualProtect(at, length, PAGE_EXECUTE_READWRITE, &old))
        return false;
    memcpy(at, bytes, length);
    VirtualProtect(at, length, old, &ignored);
    FlushInstructionCache(GetCurrentProcess(), at, length);
    return true;
}

// The entry's own four instructions elsewhere, should its bytes not go back.
static void *make_fallback(const uint8_t *entry)
{
    auto target = [&](size_t next, size_t field) {
        int32_t distance;
        memcpy(&distance, entry + field, 4);
        return (uint64_t)(entry + next + distance);
    };
    const uint64_t cookie = target(9, 5), main = target(18, 14);
    uint8_t code[48] = {
        0x48, 0x83, 0xEC, 0x28,             // sub rsp, 28h
        0xFF, 0x15, 0x16, 0, 0, 0,          // call [32]
        0x48, 0x83, 0xC4, 0x28,             // add rsp, 28h
        0xFF, 0x25, 0x14, 0, 0, 0,          // jmp [40]
    };
    memcpy(code + 32, &cookie, 8);
    memcpy(code + 40, &main, 8);
    void *page = VirtualAlloc(nullptr, sizeof code, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!page)
        return nullptr;
    memcpy(page, code, sizeof code);
    DWORD old;
    if (!VirtualProtect(page, sizeof code, PAGE_EXECUTE_READ, &old))
        return nullptr;
    FlushInstructionCache(GetCurrentProcess(), page, sizeof code);
    return page;
}

// ---------------------------------------------------------------- the program's path

// Tequila shows its program as <root>\tequila.exe while it loads a mod, so that the mod finds its folders
// (tequila-pc/src/mods/host_name.rs). The same here while the mods begin.
struct ShownAsRoot
{
    typedef LONG(NTAPI *Lock)(ULONG, ULONG *, ULONG_PTR *);
    typedef LONG(NTAPI *Unlock)(ULONG, ULONG_PTR);
    struct Name
    {
        USHORT length, maximum;
        wchar_t *text;
    };
    uint8_t *entry = nullptr;
    Name full{}, base{};
    wchar_t path[MAX_PATH + 16];

    template <class F> static bool locked(F change)
    {
        HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
        auto lock = (Lock)GetProcAddress(ntdll, "LdrLockLoaderLock");
        auto unlock = (Unlock)GetProcAddress(ntdll, "LdrUnlockLoaderLock");
        ULONG_PTR cookie = 0;
        if (!lock || !unlock || lock(0, nullptr, &cookie) < 0)
            return false;
        change();
        unlock(0, cookie);
        return true;
    }

    ShownAsRoot()
    {
        if (_snwprintf_s(path, _TRUNCATE, L"%ls\\tequila.exe", g_root) < 0)
            return;
        locked([&] {
            auto peb = (const uint8_t *)__readgsqword(0x60);
            auto image = *(const uintptr_t *)(peb + 0x10);
            auto ldr = *(uint8_t *const *)(peb + 0x18);
            if (!ldr)
                return;
            uint8_t *head = ldr + 0x10;
            for (uint8_t *at = *(uint8_t **)head; at && at != head; at = *(uint8_t **)at)
                if (*(const uintptr_t *)(at + 0x30) == image)
                {
                    entry = at;
                    break;
                }
            if (!entry)
                return;
            // (Never freed: a mod may keep the pointer.)
            const size_t bytes = (wcslen(path) + 1) * sizeof(wchar_t);
            auto text = (wchar_t *)HeapAlloc(GetProcessHeap(), 0, bytes);
            if (!text)
            {
                entry = nullptr;
                return;
            }
            memcpy(text, path, bytes);
            full = *(Name *)(entry + 0x48);
            base = *(Name *)(entry + 0x58);
            const size_t file = wcslen(g_root) + 1, all = wcslen(path);
            *(Name *)(entry + 0x48) = {(USHORT)(all * 2), (USHORT)(all * 2 + 2), text};
            *(Name *)(entry + 0x58) = {(USHORT)((all - file) * 2), (USHORT)((all - file) * 2 + 2), text + file};
        });
        if (!entry)
            say(L"warning: the program's path could not be shown as %ls", path);
    }

    ~ShownAsRoot()
    {
        if (!entry)
            return;
        auto back = [&] {
            *(Name *)(entry + 0x48) = full;
            *(Name *)(entry + 0x58) = base;
        };
        if (!locked(back))
            back();
    }
};

// ---------------------------------------------------------------- the mods

struct List
{
    wchar_t names[MAX_MODS][MAX_NAME];
    int count;
};
static List g_list;

static bool plain_dll(const wchar_t *name)
{
    const size_t length = wcslen(name);
    return length > 4 && length < MAX_NAME && !wcspbrk(name, L"\\/:<>\"|?*") && _wcsicmp(name + length - 4, L".dll") == 0;
}

static void add(const wchar_t *name)
{
    for (int i = 0; i < g_list.count; i++)
        if (_wcsicmp(g_list.names[i], name) == 0)
            return;
    if (g_list.count == MAX_MODS)
    {
        say(L"warning: %ls left out, the list is full", name);
        return;
    }
    wcscpy_s(g_list.names[g_list.count++], name);
}

// Reads the list, the core first. False: there is nothing to do.
static bool read_list()
{
    wchar_t path[MAX_PATH + 40];
    if (_snwprintf_s(path, _TRUNCATE, L"%ls\\" LIST_NAME, g_mods) < 0)
        return false;
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE)
    {
        const DWORD error = GetLastError();
        if (error != ERROR_FILE_NOT_FOUND)
            say(L"warning: %ls cannot be opened (error %lu), the usual order is used", path, error);
        for (auto name : DEFAULT_ORDER)
            add(name);
        return true;
    }
    static char bytes[32 * 1024];
    static wchar_t text[32 * 1024];
    DWORD n = 0;
    const BOOL read = ReadFile(file, bytes, sizeof bytes - 1, &n, nullptr);
    CloseHandle(file);
    if (!read)
        return false;
    const char *begin = bytes;
    if (n >= 3 && memcmp(bytes, "\xEF\xBB\xBF", 3) == 0)
        begin += 3;
    text[MultiByteToWideChar(CP_UTF8, 0, begin, (int)(bytes + n - begin), text, _countof(text) - 1)] = 0;

    static List found;
    wchar_t *rest = nullptr;
    bool core = false;
    for (wchar_t *line = wcstok_s(text, L"\r\n", &rest); line; line = wcstok_s(nullptr, L"\r\n", &rest))
    {
        while (*line == L' ' || *line == L'\t')
            line++;
        size_t end = wcslen(line);
        while (end && (line[end - 1] == L' ' || line[end - 1] == L'\t'))
            line[--end] = 0;
        if (!*line || *line == L'#')
            continue;
        if (!plain_dll(line))
        {
            say(L"warning: \"%ls\" is not a plain .dll name, left out", line);
            continue;
        }
        if (_wcsicmp(line, CORE_NAME) == 0)
            core = true;
        else if (found.count < MAX_MODS)
            wcscpy_s(found.names[found.count++], line);
    }
    if (!core)
    {
        say(L"nothing to do: " LIST_NAME L" does not name " CORE_NAME);
        return false;
    }
    add(CORE_NAME);
    for (int i = 0; i < found.count; i++)
        add(found.names[i]);
    return true;
}

static void begin_mods()
{
    if (!read_list())
        return;
    typedef void(__cdecl * Init)(uintptr_t, uint32_t);
    ShownAsRoot shown;
    int begun = 0;
    for (int i = 0; i < g_list.count; i++)
    {
        const wchar_t *name = g_list.names[i];
        wchar_t path[MAX_PATH + MAX_NAME];
        if (_snwprintf_s(path, _TRUNCATE, L"%ls\\%ls", g_mods, name) < 0)
            continue;
        if (i == 0)
        {
            say(L"%ls: begins", name);
            toji_begin_core(g_base, g_tls);
            say(L"%ls: done", name);
            begun++;
            continue;
        }
        // (Only what Tequila has loaded: a mod turned off in the Mod Manager stays off.)
        HMODULE module = GetModuleHandleW(path);
        auto init = module ? (Init)GetProcAddress(module, "bbc_mod_init") : nullptr;
        if (!module)
        {
            say(L"%ls: looked for inside " CORE_NAME, name);
            const bool inside = toji_begin_part(name, g_base, g_tls) != 0;
            say(L"%ls: %ls", name, inside ? L"done (inside " CORE_NAME L")" : L"not loaded by Tequila, left out");
            begun += inside;
            continue;
        }
        if (!init)
        {
            say(L"%ls: has no bbc_mod_init, left out", name);
            continue;
        }
        // (Ours asked `toji_bridge_waits` and did nothing then; anyone else's has already begun.)
        if (g_called && _wcsicmp(name, L"TOJIHook.dll") != 0)
        {
            say(L"%ls: begun by Tequila", name);
            begun++;
            continue;
        }
        say(L"%ls: bbc_mod_init begins", name);
        init(g_base, g_tls);
        say(L"%ls: bbc_mod_init done", name);
        begun++;
    }
    say(L"%d of %d mods begun, the game begins now", begun, g_list.count);
}

// ---------------------------------------------------------------- VISE

// VISE puts its hooks in on a thread of its own, and only where the game's code is still as it was. Our hooks
// go on top of what is there. So VISE first: wait until it says that it is done.
// (vise/core_runtime.h, VISE 1.2.0.)
static void wait_for_vise()
{
    struct Status
    {
        uint32_t size;
        int32_t state;
        uint32_t loaded, failed;
        uint64_t base, ticks;
    };
    static_assert(sizeof(Status) == 32, "vise_core_status_info");
    enum { STOPPED, WAITING, ACTIVE, FAILED };
    HMODULE core = GetModuleHandleW(L"vise_core.dll");
    if (!core)
        return;
    auto get = (int(__cdecl *)(Status *))GetProcAddress(core, "vise_core_get_status");
    if (!get)
    {
        say(L"VISE is here, but does not say when it is ready; going on");
        return;
    }
    const ULONGLONG from = GetTickCount64();
    for (;;)
    {
        Status now{};
        now.size = sizeof now;
        if (!get(&now))
        {
            say(L"VISE is here, but its state cannot be read; going on");
            return;
        }
        const ULONGLONG waited = GetTickCount64() - from;
        if (now.state == ACTIVE || now.state == FAILED)
        {
            say(L"VISE %ls after %llu ms (plugins: %u loaded, %u failed)", now.state == ACTIVE ? L"ready" : L"could not start",
                waited, now.loaded, now.failed);
            return;
        }
        // (Stopped: nothing has started it, perhaps nothing will.)
        if (waited >= (now.state == STOPPED ? 2000u : 10000u))
        {
            say(L"warning: VISE not ready after %llu ms (state %d); going on without waiting more", waited, now.state);
            return;
        }
        Sleep(10);
    }
}

// Called by `bridge_entry` in place of the game's entry. Returns where to go on.
extern "C" uintptr_t bridge_run()
{
    const bool ours = memcmp(g_entry, g_jump, PATCH) == 0;
    const bool back = write_code(g_entry, g_original, PATCH);
    if (!ours)
        say(L"warning: something else changed the game's entry after this DLL; its original bytes are back");
    if (!back)
        say(L"warning: the entry's bytes could not be put back (error %lu), going on by a copy", GetLastError());
    if (InterlockedExchange(&g_ran, 1) == 0)
    {
        wait_for_vise();
        begin_mods();
    }
    return back ? (uintptr_t)g_entry : (uintptr_t)g_fallback;
}

// ---------------------------------------------------------------- loading

static bool folders()
{
    const DWORD n = GetModuleFileNameW(g_self, g_mods, MAX_PATH);
    if (!n || n >= MAX_PATH)
        return false;
    wchar_t *cut = wcsrchr(g_mods, L'\\');
    if (!cut)
        return false;
    *cut = 0;
    wcscpy_s(g_root, g_mods);
    cut = wcsrchr(g_root, L'\\');
    if (!cut)
        return false;
    *cut = 0;
    return true;
}

static bool set_up()
{
    if (!folders())
        return false;
    wchar_t log[MAX_PATH + 40];
    if (_snwprintf_s(log, _TRUNCATE, L"%ls\\" LOG_NAME, g_mods) >= 0)
        DeleteFileW(log);
    g_base = (uintptr_t)GetModuleHandleW(nullptr);
    const wchar_t *why = L"";
    uint8_t *entry = find_entry(g_base, &why);
    if (!entry)
    {
        say(L"inactive: %ls", why);
        return false;
    }
    if (tequila_does_it())
    {
        say(L"inactive: this tequila_native.dll calls bbc_mod_init itself");
        return false;
    }
    g_tls = tls_index(g_base);
    g_fallback = make_fallback(entry);
    HMODULE pinned;
    if (!g_fallback || !GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, (LPCWSTR)&set_up, &pinned))
    {
        say(L"inactive: could not prepare (error %lu)", GetLastError());
        return false;
    }
    const uint64_t target = (uint64_t)&bridge_entry;
    static const uint8_t jump[6] = {0xFF, 0x25, 0, 0, 0, 0}; // jmp [next]
    memcpy(g_jump, jump, 6);
    memcpy(g_jump + 6, &target, 8);
    memcpy(g_original, entry, PATCH);
    g_entry = entry;
    if (!write_code(entry, g_jump, PATCH))
    {
        say(L"inactive: the game's entry cannot be changed (error %lu)", GetLastError());
        g_entry = nullptr;
        return false;
    }
    say(L"ready: base %p, entry +0x%llx, TLS index %u; waiting for the game to begin", (void *)g_base, (unsigned long long)((uintptr_t)entry - g_base), g_tls);
    return true;
}

// Asked by our `bbc_mod_init`s (TOJI.dll, TOJIHook.dll). 1: the mods will be started here, and this has not begun yet.
extern "C" __declspec(dllexport) int toji_bridge_waits()
{
    if (!g_entry || g_ran)
        return 0;
    g_called = true;
    return 1;
}

// From this DLL's DllMain. 1: the mods will be started here.
extern "C" int toji_bridge_attach(HMODULE self)
{
    g_self = self;
    return set_up();
}
