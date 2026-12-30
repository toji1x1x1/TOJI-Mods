#pragma once
#include <cstdint>

// OStimGTA washes everybody in a scene once a second, clean or not, and the game loads their look anew
// for it. It asks how dirty somebody is before each wash: after the answer "clean" the wash is left out.
// OStimGTA itself stays as it is.
namespace hook::asi {
constexpr uint64_t DIRT_LEVEL = 0xE9FD50E9639E69CCull;
constexpr float CLEAN_UP_TO = 0.02f; // As OStimGTA has it.

constexpr bool washes(uint64_t native) {
    switch (native) {
    case 0x597BAD5A9A7A26AAull: // CLEAR_PED_ENV_DIRT
    case 0x5A5BA7E8701DD98Aull: // CLEAR_PED_BLOOD_DAMAGE
    case 0xABF7260BA91C4873ull: // CLEAR_PED_BLOOD_DAMAGE_BY_ZONE
    case 0x1033B5D5ADC38651ull: // CLEAR_PED_DAMAGE_DECAL_BY_ZONE
    case 0xFDF5C2281251A7ECull: // the wear of the clothes
    case 0x778EAF02CB3EEEEBull: // the overlay of damage
    case 0x93CA7214A2F6FBF2ull: // the dirt of the outfit
    case 0x8F569CB89CA9B778ull: // the dirt a character keeps
    case 0xB97DFBC724BFCF47ull: return true;
    default: return false;
    }
}

struct Wash {
    bool clean{};
    // `on`: the switch in TOJI's menu.
    constexpr void answered(float level, bool on) { clean = on && level >= 0.0f && level <= CLEAN_UP_TO; }
    constexpr bool leaves_out(uint64_t native) const { return clean && washes(native); }
};

constexpr bool wash_after(float level, bool on, uint64_t native) {
    Wash wash{};
    wash.answered(level, on);
    return !wash.leaves_out(native);
}
static_assert(!wash_after(0.0f, true, 0x93CA7214A2F6FBF2ull));
static_assert(wash_after(0.5f, true, 0x93CA7214A2F6FBF2ull), "somebody dirty is washed");
static_assert(wash_after(-1.0f, true, 0x93CA7214A2F6FBF2ull), "no answer");
static_assert(wash_after(0.0f, false, 0x93CA7214A2F6FBF2ull), "switched off");
static_assert(wash_after(0.0f, true, DIRT_LEVEL), "nothing else is touched");
}