/*!
 * @brief Kill experience as `MaNGOS::XP` (Formulas.h) computes it.
 */

/** @brief `GetGrayLevel`. */
pub fn gray_level(pl: u32) -> u32 {
    if pl <= 5 {
        0
    } else if pl <= 39 {
        pl - 5 - pl / 10
    } else {
        pl - 1 - pl / 5
    }
}

/** @brief `GetZeroDifference`. */
pub fn zero_difference(pl: u32) -> u32 {
    match pl {
        0..=7 => 5,
        8..=9 => 6,
        10..=11 => 7,
        12..=15 => 8,
        16..=19 => 9,
        20..=29 => 11,
        30..=39 => 12,
        40..=44 => 13,
        45..=49 => 14,
        50..=54 => 15,
        55..=59 => 16,
        _ => 17,
    }
}

/** @brief `BaseGainLevelFactor`. */
pub fn base_gain_level_factor(pl: u32, victim: u32) -> f32 {
    if victim >= pl {
        let diff = (victim - pl).min(4);
        1.0 + 0.05 * diff as f32
    } else if victim > gray_level(pl) {
        let zd = zero_difference(pl);
        (zd + victim - pl) as f32 / zd as f32
    } else {
        0.0
    }
}

/** @brief `BaseGain`. */
pub fn base_gain(owner_level: u32, unit_level: u32, mob_level: u32) -> u32 {
    ((owner_level * 5 + 45) as f32 * base_gain_level_factor(unit_level, mob_level)) as u32
}

/** @brief `XP::Gain` for a player killing a creature (open world, no challenges): elite x2, template
 * multiplier, player share of the damage, kill rate. */
pub fn gain(player_level: u32, mob_level: u32, elite: bool, xp_multiplier: f32, player_damage_share: f32, rate: f32) -> u32 {
    let mut xp = base_gain(player_level, player_level, mob_level) as f32;
    if xp == 0.0 {
        return 0;
    }
    if elite {
        xp *= 2.0;
    }
    xp *= xp_multiplier;
    xp *= player_damage_share;
    xp *= rate;
    xp.round_ties_even() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /** @brief Known values: same level, +4 cap, gray. */
    fn gains() {
        assert_eq!(base_gain(10, 10, 10), 95);
        assert_eq!(base_gain(10, 10, 20), 114);
        assert_eq!(base_gain(30, 30, 5), 0);
        assert_eq!(gain(10, 10, true, 1.0, 1.0, 1.0), 190);
    }
}
