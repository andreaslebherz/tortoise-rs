/**
 * @brief Known-answer vectors for the server side of SRP6, computed with the C++ reference code.
 *
 * Mirrors AuthSocket::_SetVSFields, _HandleLogonChallenge and _HandleLogonProof step by step, using the
 * oracle's BigNumber and Sha1Hash. Output, one vector per line (hex, numbers as the C++ code prints them):
 *   login passhash s b A | v B_le32 K M_le M2
 * Build: see tools/oracle/README.md.
 */

#include "Auth/BigNumber.h"
#include "Auth/Sha1.h"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <openssl/crypto.h>
#include <string>
#include <vector>

/** @brief splitmix64 step, so the vectors are reproducible. */
static uint64_t Next(uint64_t& state)
{
    uint64_t z = (state += 0x9e3779b97f4a7c15ULL);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

/** @brief Random little-endian bytes. */
static std::vector<uint8> Bytes(uint64_t& state, size_t n)
{
    std::vector<uint8> out(n);
    for (auto& b : out)
        b = uint8(Next(state));
    return out;
}

/** @brief Bytes as lowercase hex, in the given order. */
static std::string Hex(std::vector<uint8> const& bytes)
{
    std::string s;
    char buf[3];
    for (uint8 b : bytes)
    {
        snprintf(buf, sizeof(buf), "%02x", b);
        s += buf;
    }
    return s;
}

/** @brief BN_bn2hex output as std::string. */
static std::string BnHex(BigNumber& n)
{
    char const* h = n.AsHexStr();
    std::string s(h);
    OPENSSL_free((void*)h);
    return s;
}

int main()
{
    uint64_t state = 20261206;
    BigNumber N, g;
    N.SetHexStr("894B645E89E1535BBDAD5B8B290650530801B18EBFBF5E8FAB3C82872A3E9BB7");
    g.SetDword(7);

    for (int vector = 0; vector < 200; ++vector)
    {
        std::string login = "USER" + std::to_string(vector);
        // pass hash: 20 random bytes as uppercase hex; every 16th vector has a leading zero byte
        std::vector<uint8> digest = Bytes(state, 20);
        if (vector % 16 == 0)
            digest[0] = 0;
        std::string passhash;
        for (uint8 b : digest)
        {
            char buf[3];
            snprintf(buf, sizeof(buf), "%02X", b);
            passhash += buf;
        }

        // s and b as BN_rand(top=0,bottom=1) would make them: full length, top bit set, odd
        std::vector<uint8> sBytes = Bytes(state, 32), bBytes = Bytes(state, 19), aBytes = Bytes(state, 32);
        sBytes[0] |= 1; sBytes[31] |= 0x80;
        bBytes[0] |= 1; bBytes[18] |= 0x80;
        BigNumber s, b, A;
        s.SetBinary(sBytes.data(), 32);
        b.SetBinary(bBytes.data(), 19);
        A.SetBinary(aBytes.data(), 32);

        // _SetVSFields
        BigNumber I;
        I.SetHexStr(passhash.c_str());
        uint8 mDigest[SHA_DIGEST_LENGTH];
        memset(mDigest, 0, SHA_DIGEST_LENGTH);
        if (I.GetNumBytes() <= SHA_DIGEST_LENGTH)
            memcpy(mDigest, I.AsByteArray().data(), I.GetNumBytes());
        std::reverse(mDigest, mDigest + SHA_DIGEST_LENGTH);
        Sha1Hash sha;
        sha.UpdateData(s.AsByteArray());
        sha.UpdateData(mDigest, SHA_DIGEST_LENGTH);
        sha.Finalize();
        BigNumber x;
        x.SetBinary(sha.GetDigest(), sha.GetLength());
        BigNumber v = g.ModExp(x, N);

        // _HandleLogonChallenge
        BigNumber gmod = g.ModExp(b, N);
        BigNumber B = ((v * 3) + gmod) % N;

        // _HandleLogonProof
        sha.Initialize();
        sha.UpdateBigNumbers(&A, &B, nullptr);
        sha.Finalize();
        BigNumber u;
        u.SetBinary(sha.GetDigest(), 20);
        BigNumber S = (A * (v.ModExp(u, N))).ModExp(b, N);
        uint8 t[32], t1[16], vK[40];
        memcpy(t, S.AsByteArray(32).data(), 32);
        for (int i = 0; i < 16; ++i) t1[i] = t[i * 2];
        sha.Initialize(); sha.UpdateData(t1, 16); sha.Finalize();
        for (int i = 0; i < 20; ++i) vK[i * 2] = sha.GetDigest()[i];
        for (int i = 0; i < 16; ++i) t1[i] = t[i * 2 + 1];
        sha.Initialize(); sha.UpdateData(t1, 16); sha.Finalize();
        for (int i = 0; i < 20; ++i) vK[i * 2 + 1] = sha.GetDigest()[i];
        BigNumber K;
        K.SetBinary(vK, 40);
        uint8 hash[20];
        sha.Initialize(); sha.UpdateBigNumbers(&N, nullptr); sha.Finalize();
        memcpy(hash, sha.GetDigest(), 20);
        sha.Initialize(); sha.UpdateBigNumbers(&g, nullptr); sha.Finalize();
        for (int i = 0; i < 20; ++i) hash[i] ^= sha.GetDigest()[i];
        BigNumber t3;
        t3.SetBinary(hash, 20);
        sha.Initialize(); sha.UpdateData(login); sha.Finalize();
        uint8 t4[SHA_DIGEST_LENGTH];
        memcpy(t4, sha.GetDigest(), SHA_DIGEST_LENGTH);
        sha.Initialize();
        sha.UpdateBigNumbers(&t3, nullptr);
        sha.UpdateData(t4, SHA_DIGEST_LENGTH);
        sha.UpdateBigNumbers(&s, &A, &B, &K, nullptr);
        sha.Finalize();
        BigNumber M;
        M.SetBinary(sha.GetDigest(), 20);
        std::vector<uint8> mDigestBytes(sha.GetDigest(), sha.GetDigest() + 20);
        sha.Initialize();
        sha.UpdateBigNumbers(&A, &M, &K, nullptr);
        sha.Finalize();
        std::vector<uint8> m2(sha.GetDigest(), sha.GetDigest() + 20);

        std::printf("%s %s %s %s %s | %s %s %s %s %s\n", login.c_str(), passhash.c_str(), Hex(sBytes).c_str(),
                    Hex(bBytes).c_str(), Hex(aBytes).c_str(), BnHex(v).c_str(), Hex(B.AsByteArray(32)).c_str(),
                    BnHex(K).c_str(), Hex(mDigestBytes).c_str(), Hex(m2).c_str());
    }
    return 0;
}
