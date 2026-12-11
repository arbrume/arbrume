// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/encoding.glsl`: the species and the burn state share one byte.

/// Burn state of a cell that cannot burn.
pub const NON_FLAMMABLE: u8 = 0;
/// Burn state of a cell that can burn.
pub const FLAMMABLE: u8 = 1;
/// Burn state of a cell on fire.
pub const BURNING: u8 = 2;
/// Burn state of a cell that burned.
pub const BURNED: u8 = 3;

/// The burn state of a cell byte (`decodeBurnFlag`).
#[must_use]
pub fn decode_burn_flag(s: u8) -> u8 {
    (s >> 6) & 0x3
}

/// The cell byte `s` with the burn state `val` (`encodeBurnFlag`).
#[must_use]
pub fn encode_burn_flag(s: u8, val: u8) -> u8 {
    (s & 0x3F) | ((val & 0x3) << 6)
}

/// The species of a cell byte (`decodeSpecies`).
#[must_use]
pub fn decode_species(s: u8) -> u32 {
    u32::from(s & 0x3F)
}

/// The cell byte `s` with the species `val` (`encodeSpecies`).
#[must_use]
pub fn encode_species(s: u8, val: u32) -> u8 {
    (s & 0xC0) | (val & 0x3F) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn species_and_burn_state_do_not_disturb_each_other() {
        let cell = encode_burn_flag(encode_species(0, 37), BURNING);
        assert_eq!(decode_species(cell), 37);
        assert_eq!(decode_burn_flag(cell), BURNING);
        let cell = encode_species(cell, 63);
        assert_eq!(decode_burn_flag(cell), BURNING);
        assert_eq!(decode_species(encode_burn_flag(cell, BURNED)), 63);
    }
}
