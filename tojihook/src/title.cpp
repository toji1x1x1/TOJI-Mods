#include "title.h"
#include <Windows.h>
#include <atomic>
#include <cstring>

namespace hook::title {
namespace {
uintptr_t base = 0;
// What was found good once stays so. (Asking Windows about the memory twice for every single call
// is most of what a call costs, and a busy plugin makes hundreds of them on every frame.)
std::atomic<const Entry *> good[4096];
std::atomic<const Entry *> &place_of(const Entry &entry) { return good[(entry.rva >> 4) % 4096]; }

// All addresses belong to the single title image supplied by the BBC loader.
bool accessible(uintptr_t address, size_t size, bool executable = false) {
    MEMORY_BASIC_INFORMATION info{};
    if (!VirtualQuery(reinterpret_cast<void *>(address), &info, sizeof info) ||
        info.State != MEM_COMMIT || (info.Protect & (PAGE_NOACCESS | PAGE_GUARD))) return false;
    constexpr DWORD code = PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    constexpr DWORD data = PAGE_READONLY | PAGE_READWRITE | PAGE_WRITECOPY;
    if (!(info.Protect & (executable ? code : code | data))) return false;
    return size <= info.RegionSize - (address - reinterpret_cast<uintptr_t>(info.BaseAddress));
}
}

// Tequila's Native Rendering runs the same title inside its own program: more sections
// at the end, another entry point, and the original values kept in `.pcdata`.
static bool native_of(uintptr_t image, const IMAGE_NT_HEADERS64 &nt, const Profile &p) {
#pragma pack(push, 1)
    struct Kept {
        char magic[8];
        uint8_t hash[32];
        uint64_t image_base;
        uint32_t size_of_image, entry, imports, sections;
    } kept;
#pragma pack(pop)
    if (nt.OptionalHeader.SizeOfImage <= p.image_size || !p.mapped_entry) return false;
    const auto *section = IMAGE_FIRST_SECTION(&nt);
    const unsigned count = nt.FileHeader.NumberOfSections;
    if (count > 96 || !accessible(reinterpret_cast<uintptr_t>(section), count * sizeof *section)) return false;
    for (unsigned i = 0; i < count; ++i) {
        if (std::memcmp(section[i].Name, ".pcdata", 8)) continue;
        const uintptr_t at = image + section[i].VirtualAddress;
        if (section[i].Misc.VirtualSize < sizeof kept || !accessible(at, sizeof kept)) return false;
        std::memcpy(&kept, reinterpret_cast<const void *>(at), sizeof kept);
        return !std::memcmp(kept.magic, "HUSTLER2", 8) && kept.sections + 2 == count &&
               kept.size_of_image == p.image_size && kept.entry == p.entry_point;
    }
    return false;
}

bool matches(uintptr_t image, const Entry &entry) {
    const auto field = image + entry.rva + entry.id_offset;
    if (!accessible(field, sizeof(entry.id))) return false;
    uint64_t actual;
    std::memcpy(&actual, reinterpret_cast<const void *>(field), sizeof actual);
    return actual == entry.id;
}

const Profile *identify(uintptr_t image, const Profile *profiles, size_t count) {
    if (image < 0x10000 || image > UINTPTR_MAX - UINT32_MAX ||
        !accessible(image, sizeof(IMAGE_DOS_HEADER))) return nullptr;
    const auto *dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(image);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew < 64 || dos->e_lfanew > 4096 ||
        !accessible(image + dos->e_lfanew, sizeof(IMAGE_NT_HEADERS64))) return nullptr;
    const auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(image + dos->e_lfanew);
    const auto &opt = nt->OptionalHeader;
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_AMD64 ||
        opt.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC) return nullptr;

    const Profile *found = nullptr;
    for (size_t i = 0; i < count; ++i) {
        const auto &p = profiles[i];
        if (nt->FileHeader.TimeDateStamp != p.stamp || !valid_profile(p)) continue;
        const bool native = opt.SizeOfImage != p.image_size;
        if (native && !native_of(image, *nt, p)) continue;
        // VDA clears the PE entry RVA. The BBC loader restores the original
        // entry bytes before calling mod init, so we can still verify this build.
        if (opt.AddressOfEntryPoint != p.entry_point) {
            if ((opt.AddressOfEntryPoint != 0 && !native) || !p.mapped_entry ||
                !accessible(image + p.entry_point, p.mapped_entry->size()) ||
                std::memcmp(reinterpret_cast<const void *>(image + p.entry_point),
                            p.mapped_entry->data(), p.mapped_entry->size())) continue;
        }
        if (!accessible(image + p.script, p.script_entry.size()) ||
            std::memcmp(reinterpret_cast<void *>(image + p.script), p.script_entry.data(), p.script_entry.size()) ||
            !accessible(image + p.unlock, p.unlock_entry.size()) ||
            !accessible(image + p.lock, 0x14) || !accessible(image + p.frame, 4) ||
            !accessible(image + p.ped, 8)) continue;
        // Existing BBC mods may detour timer entries. Their embedded ids remain intact.
        const auto *frame = lookup(p, BBCVI_GET_FRAME_COUNT);
        const auto *player = lookup(p, BBCVI_PLAYER_PED_ID);
        if (!frame || !player || !matches(image, *frame) || !matches(image, *player)) continue;
        if (found) return nullptr; // Ambiguous profiles must fail closed.
        found = &p;
    }
    return found;
}

static const Profile *identify_known(uintptr_t image) {
    size_t count;
    const Profile *rows = known_profiles(count);
    return identify(image, rows, count);
}

bool profile_matches(uintptr_t image) { return identify_known(image) != nullptr; }

bool bind(uintptr_t image) {
    const Profile *p = identify_known(image);
    if (!p || !accessible(image + p->script, p->script_entry.size(), true) ||
        !accessible(image + p->unlock, p->unlock_entry.size(), true)) return false;
    select_profile(*p);
    for (auto &one : good) one.store(nullptr, std::memory_order_relaxed);
    base = image;
    return true;
}

Handler resolve(const Entry &entry) {
    if (!base) return nullptr;
    const uintptr_t address = base + entry.rva;
    auto &known = place_of(entry);
    if (known.load(std::memory_order_acquire) != &entry) {
        if (!accessible(address, 1, true) || !matches(base, entry)) return nullptr;
        known.store(&entry, std::memory_order_release);
    }
    // Always call the public wrapper entry, preserving other mods' detours.
    return reinterpret_cast<Handler>(address);
}

bool eligible() {
    if (*reinterpret_cast<volatile uintptr_t *>(base + active_profile().ped) < 0x10000) return false;
    const auto current = reinterpret_cast<uintptr_t (*)()>(base + active_profile().script);
    return current() >= 0x10000;
}
}
