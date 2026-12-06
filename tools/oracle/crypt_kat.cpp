/**
 * @brief Known-answer vectors for the world header cipher, computed with the reference AuthCrypt.
 * Output per vector: "<key hex> <plain hex> <encrypted hex> <decrypt-of-plain hex>" for 40 headers each.
 */

#include "Auth/AuthCrypt.h"

#include <cstdint>
#include <cstdio>
#include <vector>

/** @brief splitmix64 step. */
static uint64_t Next(uint64_t& s)
{
    uint64_t z = (s += 0x9e3779b97f4a7c15ULL);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

/** @brief Prints bytes as hex. */
static void Hex(std::vector<uint8> const& v)
{
    for (uint8 b : v)
        std::printf("%02x", b);
}

int main()
{
    uint64_t state = 77;
    for (int vector = 0; vector < 50; ++vector)
    {
        std::vector<uint8> key(vector % 7 == 0 ? 39 : 40);
        for (auto& b : key)
            b = uint8(Next(state));
        AuthCrypt enc, dec;
        enc.SetKey(key);
        enc.Init();
        dec.SetKey(key);
        dec.Init();
        for (int h = 0; h < 40; ++h)
        {
            std::vector<uint8> plain(6), wire, back;
            for (auto& b : plain)
                b = uint8(Next(state));
            wire = plain;
            enc.EncryptSend(wire.data(), 4);
            back = plain;
            dec.DecryptRecv(back.data(), 6);
            Hex(key); std::printf(" "); Hex(plain); std::printf(" "); Hex(wire); std::printf(" "); Hex(back); std::printf("\n");
        }
    }
}
