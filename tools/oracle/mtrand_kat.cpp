/**
 * @brief Known-answer sequences of the reference MTRand (dep/include/mersennetwister) and the Util.cpp
 * helpers on top of it. One line per draw: "<seed> <kind> <arg> <result>"; doubles and floats as bits.
 */

#include "mersennetwister/MersenneTwister.h"

#include <cinttypes>
#include <cstdio>
#include <cstring>

int main()
{
    for (uint64_t seed = 1; seed <= 30; ++seed)
    {
        uint64_t key64 = seed * 0x9E3779B97F4A7C15ULL;
        uint32 key[2] = { uint32(key64), uint32(key64 >> 32) };
        MTRand r;
        r.seed(key, 2);
        for (int i = 0; i < 700; ++i)
        {
            uint32 n = (i * 2654435761u) >> (i % 32);
            switch (i % 5)
            {
                case 0: std::printf("%" PRIu64 " int 0 %u\n", seed, r.randInt()); break;
                case 1: std::printf("%" PRIu64 " int_to %u %u\n", seed, n, r.randInt(n)); break;
                case 2: { double d = r.randExc(); uint64_t b; std::memcpy(&b, &d, 8); std::printf("%" PRIu64 " exc 0 %016" PRIx64 "\n", seed, b); break; }
                case 3: { int32 lo = -int32(n % 1000), hi = int32(n % 5000); std::printf("%" PRIu64 " irand %d,%d %d\n", seed, lo, hi, int32(r.randInt(hi - lo)) + lo); break; }
                case 4: { float lo = float(n % 100) * 0.37f, hi = lo + float(n % 977) * 1.3f; float f = r.randExc(hi - lo) + lo; uint32 b; std::memcpy(&b, &f, 4); std::printf("%" PRIu64 " frand %08x,%08x %08x\n", seed, *(uint32*)&lo, *(uint32*)&hi, b); break; }
            }
        }
    }
}
