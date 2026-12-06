/**
 * @brief Canonical digests of DBC files as the C++ DBCFileLoader reads them (L2 data parity).
 *
 * Input on stdin: "<file> <format>" per line. Output: "<file> <records> <fnv64>" per line, where the hash
 * covers every kept field (format codes other than x/X): integers in decimal, floats as their 32-bit
 * pattern in hex, strings raw; fields separated by 0x1f, records by '\n'.
 * Usage: dbc_dump <dbc-dir> < list
 */

#include "Database/DBCFileLoader.h"

#include <cinttypes>
#include <cstdio>
#include <cstring>
#include <iostream>
#include <string>

/** @brief FNV-1a over a byte range, continuing from h. */
static uint64_t Fnv(uint64_t h, void const* data, size_t size)
{
    auto const* p = static_cast<unsigned char const*>(data);
    for (size_t i = 0; i < size; ++i)
    {
        h ^= p[i];
        h *= 0x100000001b3ULL;
    }
    return h;
}

/** @brief FNV-1a of a string, continuing from h. */
static uint64_t Fnv(uint64_t h, std::string const& s)
{
    return Fnv(h, s.data(), s.size());
}

int main(int argc, char** argv)
{
    if (argc != 2)
        return 2;
    std::string file, fmt;
    while (std::cin >> file >> fmt)
    {
        DBCFileLoader loader;
        if (!loader.Load((std::string(argv[1]) + "/" + file).c_str(), fmt.c_str()))
        {
            std::printf("%s missing 0\n", file.c_str());
            continue;
        }
        uint64_t h = 0xcbf29ce484222325ULL;
        for (uint32 r = 0; r < loader.GetNumRows(); ++r)
        {
            DBCFileLoader::Record rec = loader.getRecord(r);
            bool first = true;
            for (size_t f = 0; f < fmt.size(); ++f)
            {
                char code = fmt[f];
                if (code == 'x' || code == 'X')
                    continue;
                if (!first)
                    h = Fnv(h, "\x1f", 1);
                first = false;
                char buf[32];
                switch (code)
                {
                    case 'f': { float v = rec.getFloat(f); uint32_t bits; std::memcpy(&bits, &v, 4); std::snprintf(buf, sizeof(buf), "%08x", bits); h = Fnv(h, std::string(buf)); break; }
                    case 'b': std::snprintf(buf, sizeof(buf), "%u", unsigned(rec.getUInt8(f))); h = Fnv(h, std::string(buf)); break;
                    case 'l': h = Fnv(h, std::string(rec.getUInt(f) ? "1" : "0")); break;
                    case 's': h = Fnv(h, std::string(rec.getString(f))); break;
                    default: std::snprintf(buf, sizeof(buf), "%u", rec.getUInt(f)); h = Fnv(h, std::string(buf)); break;
                }
            }
            h = Fnv(h, "\n", 1);
        }
        std::printf("%s %u %016" PRIx64 "\n", file.c_str(), loader.GetNumRows(), h);
    }
    return 0;
}
