// has_mods: the kit alone leaves the hook idle, any script or plugin wakes it.
#include "runtime.h"
#include <cstdio>
#include <fstream>
namespace fs = std::filesystem;
int main() {
    const auto root = fs::temp_directory_path() / "toji-idle-test";
    int bad = 0;
    auto expect = [&](const char *what, bool want) {
        const bool got = hook::has_mods(root);
        std::printf("%-28s %s\n", what, got == want ? "ok" : "WRONG");
        bad += got != want;
    };
    auto put = [&](const char *name) { fs::create_directories((root / name).parent_path()); std::ofstream(root / name) << "x"; };
    fs::remove_all(root);
    expect("no folder", false);
    for (auto dir : {"plugins", "scripts", "vice"}) fs::create_directories(root / dir);
    for (auto file : {"compat/ViceHook.dll", "compat/vise-luau.asi", "lib/prompt_helpers.luau", "vise.log",
                      "THIRD-PARTY-NOTICES.txt", "json-LICENSE.MIT", "scripts/.data/old.json", "vice/OStimGTA.ini"}) put(file);
    expect("only the kit", false);
    for (auto file : {"scripts/a.luau", "vice/b.asi", "plugins/c/d.dll", "e.dll", "f.ASI", "g.luau"}) {
        put(file);
        expect(file, true);
        fs::remove(root / file);
    }
    expect("kit again", false);
    fs::remove_all(root);
    return bad;
}