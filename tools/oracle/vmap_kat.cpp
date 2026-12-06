/**
 * @brief Line-of-sight and height answers of the reference vmap code (VMapManager2 and friends, linked from
 * the oracle sources) for queries read from stdin.
 *
 * Input lines: "map x1 y1 z1 x2 y2 z2 hz dist" with each float as its 32-bit pattern in hex.
 * Output lines: "<los 0|1> <height bits hex>" for isInLineOfSight(map, p1, p2) and getHeight(map, x1, y1, hz, dist).
 * Usage: vmap_kat <vmaps dir> < queries
 */

#include "VMapManager2.h"
#include "VMapDefinitions.h"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <set>

namespace VMAP
{
    /** @brief Same as TileAssembler.cpp, which the harness does not link. */
    bool readChunk(FILE* rf, char* dest, const char* compare, uint32 len)
    {
        if (fread(dest, sizeof(char), len, rf) != len) return false;
        return memcmp(dest, compare, len) == 0;
    }
}

/** @brief Hex bit pattern to float. */
static float F(unsigned bits)
{
    float f;
    std::memcpy(&f, &bits, 4);
    return f;
}

int main(int argc, char** argv)
{
    VMAP::VMapManager2 vm;
    std::set<unsigned> loaded;
    unsigned map, b[8];
    while (std::scanf("%u %x %x %x %x %x %x %x %x", &map, &b[0], &b[1], &b[2], &b[3], &b[4], &b[5], &b[6], &b[7]) == 9)
    {
        if (loaded.insert(map).second)
            for (int x = 0; x < 64; ++x)
                for (int y = 0; y < 64; ++y)
                    vm.loadMap(argv[1], map, x, y);
        bool los = vm.isInLineOfSight(map, F(b[0]), F(b[1]), F(b[2]), F(b[3]), F(b[4]), F(b[5]));
        float h = vm.getHeight(map, F(b[0]), F(b[1]), F(b[6]), F(b[7]));
        unsigned hb;
        std::memcpy(&hb, &h, 4);
        std::printf("%d %08x\n", los ? 1 : 0, hb);
    }
    return 0;
}
