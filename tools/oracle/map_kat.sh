#!/bin/sh
# @brief Builds map_kat from the reference GridMap.cpp/GridMap.h text and writes per-tile digests of
# height, area, liquid level and terrain type at 1000 seeded points per tile (L1/L2 terrain parity).
# Usage: tools/oracle/map_kat.sh <core> <maps-dir> > crates/tw-data/tests/maps_cpp.txt
set -e
CORE=$1; MAPS=$2
OUT=$(mktemp -d)
GM_H=$CORE/src/game/Maps/GridMap.h
GM_CPP=$CORE/src/game/Maps/GridMap.cpp
{
  echo '#include <cstdio>'
  echo '#include <cstdint>'
  echo '#include <cstring>'
  echo '#include <cinttypes>'
  echo '#include <string>'
  echo '#include <dirent.h>'
  echo '#include "Platform/Define.h"'
  echo '#define SIZE_OF_GRIDS 533.33333f'
  echo '#define MAP_RESOLUTION 128'
  sed -n '/^#define MAX_HEIGHT/,/^#define DEFAULT_WATER_SEARCH/p' "$GM_H"
  echo '#include "Maps/GridMapDefines.h"'
  echo 'struct { void outError(const char*, ...) {} } sLog;'
  echo 'class GridMapLiquidDataStub;'
  sed -n '/^class GridMap$/,/^};/p' "$GM_H" | grep -v "getLiquidStatus\|ExistMap\|ExistVMap"
  sed -n '/^char const\* MAP_MAGIC/,/^char const\* MAP_LIQUID_MAGIC/p' "$GM_CPP"
  sed -n '/^GridMap::GridMap()/,/^uint8 GridMap::getTerrainType/p' "$GM_CPP" | sed '$d'
  sed -n '/^uint8 GridMap::getTerrainType/,/^}/p' "$GM_CPP"
  cat <<'MAIN'
static uint64_t Next(uint64_t& s) { uint64_t z = (s += 0x9e3779b97f4a7c15ULL); z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL; z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL; return z ^ (z >> 31); }
static uint64_t Fnv(uint64_t h, void const* d, size_t n) { auto p = (unsigned char const*)d; for (size_t i = 0; i < n; ++i) { h ^= p[i]; h *= 0x100000001b3ULL; } return h; }
int main(int argc, char** argv)
{
    DIR* dir = opendir(argv[1]);
    std::string names[4096]; int count = 0;
    while (dirent* e = readdir(dir)) { std::string n = e->d_name; if (n.size() == 11 && n.substr(7) == ".map") names[count++] = n; }
    closedir(dir);
    std::sort(names, names + count);
    for (int t = 0; t < count; ++t)
    {
        GridMap grid;
        if (!grid.loadData((std::string(argv[1]) + "/" + names[t]).c_str())) { printf("%s bad\n", names[t].c_str()); continue; }
        int gy = std::stoi(names[t].substr(3, 2)), gx = std::stoi(names[t].substr(5, 2));
        uint64_t seed = 0x5eed0000ULL + t, h = 0xcbf29ce484222325ULL;
        for (int i = 0; i < 1000; ++i)
        {
            float u = float(Next(seed) >> 40) / float(1 << 24), v = float(Next(seed) >> 40) / float(1 << 24);
            float x = (32.0f - float(gx) - u) * SIZE_OF_GRIDS, y = (32.0f - float(gy) - v) * SIZE_OF_GRIDS;
            float z = grid.getHeight(x, y), l = grid.getLiquidLevel(x, y);
            uint16 area = grid.getArea(x, y); uint8 tt = grid.getTerrainType(x, y);
            h = Fnv(h, &x, 4); h = Fnv(h, &y, 4); h = Fnv(h, &z, 4); h = Fnv(h, &l, 4); h = Fnv(h, &area, 2); h = Fnv(h, &tt, 1);
        }
        printf("%s %016" PRIx64 "\n", names[t].c_str(), h);
    }
}
MAIN
} > "$OUT/map_kat.cpp"
sed -i '1i #include <algorithm>' "$OUT/map_kat.cpp"
g++ -std=c++17 -O2 -ffp-contract=off -I"$CORE/src/framework" -I"$CORE/src/shared" -I"$CORE/src/game" -I"$CORE/dep/include" \
    -I"$(dirname "$0")/../../../oracle/build" "$OUT/map_kat.cpp" -o "$OUT/map_kat"
"$OUT/map_kat" "$MAPS"
