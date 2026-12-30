#include "title.h"
#include <Windows.h>
#include <cstdio>
#include <cstring>
#include <vector>

#define CHECK(x) do { if (!(x)) { std::fprintf(stderr, "Failed %s at %d\n", #x, __LINE__); return 1; } } while (0)

int main() {
    using namespace hook;
    // Two invented test images, with different hook locations AND native RVAs.
    constexpr Entry a[]{{BBCVI_GET_FRAME_COUNT, 0x2000, 32}, {BBCVI_PLAYER_PED_ID, 0x2100, 48}};
    constexpr Entry b[]{{BBCVI_GET_FRAME_COUNT, 0x3200, 40}, {BBCVI_PLAYER_PED_ID, 0x3700, 24}};
    const Profile profiles[]{
        {"fixture-a", 11, 0x5000, 0x1200, 0x1500, 0x1700, 0x1800, 0x1900, 0x1600, {1}, {2}, a, 2},
        {"fixture-b", 12, 0x6000, 0x3000, 0x3600, 0x3800, 0x3900, 0x3a00, 0x3500, {3}, {4}, b, 2}
    };
    for (const auto &p : profiles) {
        std::vector<uint8_t> image(p.image_size);
        auto *dos = reinterpret_cast<IMAGE_DOS_HEADER *>(image.data());
        dos->e_magic = IMAGE_DOS_SIGNATURE;
        dos->e_lfanew = 128;
        auto *nt = reinterpret_cast<IMAGE_NT_HEADERS64 *>(image.data() + 128);
        nt->Signature = IMAGE_NT_SIGNATURE;
        nt->FileHeader.Machine = IMAGE_FILE_MACHINE_AMD64;
        nt->FileHeader.TimeDateStamp = p.stamp;
        nt->OptionalHeader.Magic = IMAGE_NT_OPTIONAL_HDR64_MAGIC;
        nt->OptionalHeader.SizeOfImage = p.image_size;
        nt->OptionalHeader.AddressOfEntryPoint = p.entry_point;
        std::memcpy(image.data() + p.script, p.script_entry.data(), p.script_entry.size());
        for (size_t i = 0; i < p.count; ++i) {
            auto &e = p.entries[i];
            std::memcpy(image.data() + e.rva + e.id_offset, &e.id, 8);
        }
        const auto base = reinterpret_cast<uintptr_t>(image.data());
        CHECK(title::identify(base, profiles, 2) == &p);
        CHECK(!title::profile_matches(base));
        nt->OptionalHeader.AddressOfEntryPoint = 0;
        CHECK(!title::identify(base, profiles, 2)); // No signature on these profiles.
        auto mapped = p;
        mapped.mapped_entry = std::array<uint8_t, 14>{0x48, 0x83};
        std::memcpy(image.data() + p.entry_point, mapped.mapped_entry->data(), mapped.mapped_entry->size());
        CHECK(title::identify(base, &mapped, 1) == &mapped);
        const Profile mapped_twins[]{mapped, mapped};
        CHECK(!title::identify(base, mapped_twins, 2));
        image[p.script] ^= 1;
        CHECK(!title::identify(base, &mapped, 1));
        image[p.script] ^= 1;
        mapped.entry_point = p.image_size - 1;
        CHECK(!valid_profile(mapped));
        nt->OptionalHeader.AddressOfEntryPoint = p.entry_point;
        auto copy = p;
        copy.image_size = 0x1000;
        CHECK(!valid_profile(copy));
        const Profile twins[]{p,p};
        CHECK(!title::identify(base, twins, 2));
        select_profile(p);
        CHECK(lookup(BBCVI_PLAYER_PED_ID) == &p.entries[1]);
        image[p.entries[0].rva + p.entries[0].id_offset] ^= 1;
        CHECK(!title::identify(base, profiles, 2));
        image[p.entries[0].rva + p.entries[0].id_offset] ^= 1;
        nt->FileHeader.TimeDateStamp = 99;
        CHECK(!title::identify(base, profiles, 2));

        // The same title inside Tequila's native program.
        nt->FileHeader.TimeDateStamp = p.stamp;
        auto original = p;
        original.mapped_entry = mapped.mapped_entry;
        std::vector<uint8_t> grown = image;
        grown.resize(p.image_size + 0x2000);
        auto *big = reinterpret_cast<IMAGE_NT_HEADERS64 *>(grown.data() + 128);
        big->OptionalHeader.SizeOfImage = p.image_size + 0x2000;
        big->OptionalHeader.AddressOfEntryPoint = p.image_size + 0x1000;
        big->FileHeader.NumberOfSections = 3;
        big->FileHeader.SizeOfOptionalHeader = sizeof big->OptionalHeader;
        const auto native = reinterpret_cast<uintptr_t>(grown.data());
        CHECK(!title::identify(native, &original, 1)); // Bigger, but nothing says why.
        auto *section = IMAGE_FIRST_SECTION(big) + 1;
        std::memcpy(section->Name, ".pcdata", 8);
        section->VirtualAddress = p.image_size;
        section->Misc.VirtualSize = 0x100;
        uint8_t *kept = grown.data() + p.image_size;
        const uint32_t values[]{p.image_size, p.entry_point, 0, 1};
        std::memcpy(kept, "HUSTLER2", 8);
        std::memcpy(kept + 48, values, sizeof values);
        CHECK(title::identify(native, &original, 1) == &original);
        CHECK(!title::identify(native, &p, 1)); // No entry bytes to verify.
        for (size_t at : {size_t(0), size_t(48), size_t(52), size_t(60)}) {
            kept[at] ^= 1;
            CHECK(!title::identify(native, &original, 1));
            kept[at] ^= 1;
        }
        grown[p.entry_point] ^= 1;
        CHECK(!title::identify(native, &original, 1));
    }
}
