/*!
 * @brief Login protocol of the 1.12 client: SRP6 maths (server and client side) and the auth packets.
 *
 * Byte conventions follow the C++ `BigNumber` exactly: numbers travel little-endian, are hashed in their
 * minimal length, and are stored in the database as uppercase hex. Any difference breaks logins.
 */

pub mod bignum;
pub mod packets;
pub mod random;
pub mod srp6;
pub mod world;
