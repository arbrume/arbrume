//! Species presets embedded in the library.
//!
//! Each preset is a species file in `crates/arbrume-gen/species/`, compiled into the
//! binary. To add one, drop `<name>.toml` in that directory and add its line to
//! [`PRESETS`]; the tests generate and export every preset. `docs/species.md` describes
//! the library.

use arbrume_core::species::Species;

/// Name and TOML text of every preset, sorted by name.
const PRESETS: &[(&str, &str)] = &[
    ("acacia_like", include_str!("../species/acacia_like.toml")),
    ("aloe_like", include_str!("../species/aloe_like.toml")),
    (
        "areca_palm_like",
        include_str!("../species/areca_palm_like.toml"),
    ),
    (
        "ascending_spruce_like",
        include_str!("../species/ascending_spruce_like.toml"),
    ),
    ("bamboo_like", include_str!("../species/bamboo_like.toml")),
    ("banana_like", include_str!("../species/banana_like.toml")),
    (
        "barrel_sponge_like",
        include_str!("../species/barrel_sponge_like.toml"),
    ),
    (
        "beach_grass_like",
        include_str!("../species/beach_grass_like.toml"),
    ),
    (
        "bed_perennial_like",
        include_str!("../species/bed_perennial_like.toml"),
    ),
    (
        "birch_clump_like",
        include_str!("../species/birch_clump_like.toml"),
    ),
    ("birch_like", include_str!("../species/birch_like.toml")),
    (
        "bird_of_paradise_like",
        include_str!("../species/bird_of_paradise_like.toml"),
    ),
    (
        "bluebell_like",
        include_str!("../species/bluebell_like.toml"),
    ),
    (
        "boston_fern_like",
        include_str!("../species/boston_fern_like.toml"),
    ),
    ("broadleaf", include_str!("../species/broadleaf.toml")),
    (
        "bull_kelp_like",
        include_str!("../species/bull_kelp_like.toml"),
    ),
    (
        "buttercup_like",
        include_str!("../species/buttercup_like.toml"),
    ),
    (
        "calathea_like",
        include_str!("../species/calathea_like.toml"),
    ),
    ("cedar_hedge", include_str!("../species/cedar_hedge.toml")),
    (
        "clump_grass_like",
        include_str!("../species/clump_grass_like.toml"),
    ),
    ("conifer", include_str!("../species/conifer.toml")),
    (
        "corn_plant_like",
        include_str!("../species/corn_plant_like.toml"),
    ),
    (
        "cotton_grass_like",
        include_str!("../species/cotton_grass_like.toml"),
    ),
    (
        "cow_parsley_like",
        include_str!("../species/cow_parsley_like.toml"),
    ),
    ("creeper_like", include_str!("../species/creeper_like.toml")),
    ("cypress_like", include_str!("../species/cypress_like.toml")),
    (
        "dandelion_like",
        include_str!("../species/dandelion_like.toml"),
    ),
    (
        "dome_cedar_like",
        include_str!("../species/dome_cedar_like.toml"),
    ),
    (
        "dragon_tree_like",
        include_str!("../species/dragon_tree_like.toml"),
    ),
    (
        "dumb_cane_like",
        include_str!("../species/dumb_cane_like.toml"),
    ),
    (
        "echeveria_like",
        include_str!("../species/echeveria_like.toml"),
    ),
    (
        "elephant_ear_like",
        include_str!("../species/elephant_ear_like.toml"),
    ),
    (
        "envelope_tree",
        include_str!("../species/envelope_tree.toml"),
    ),
    (
        "excurrent_conifer",
        include_str!("../species/excurrent_conifer.toml"),
    ),
    (
        "excurrent_conifer_broomed",
        include_str!("../species/excurrent_conifer_broomed.toml"),
    ),
    (
        "feather_grass_like",
        include_str!("../species/feather_grass_like.toml"),
    ),
    ("fern_like", include_str!("../species/fern_like.toml")),
    ("fescue_like", include_str!("../species/fescue_like.toml")),
    (
        "fiddle_leaf_fig_like",
        include_str!("../species/fiddle_leaf_fig_like.toml"),
    ),
    ("fir_broom", include_str!("../species/fir_broom.toml")),
    (
        "fireweed_like",
        include_str!("../species/fireweed_like.toml"),
    ),
    (
        "forest_grown_broadleaf",
        include_str!("../species/forest_grown_broadleaf.toml"),
    ),
    (
        "foxglove_like",
        include_str!("../species/foxglove_like.toml"),
    ),
    (
        "globe_cedar_like",
        include_str!("../species/globe_cedar_like.toml"),
    ),
    (
        "hair_grass_like",
        include_str!("../species/hair_grass_like.toml"),
    ),
    ("heather_like", include_str!("../species/heather_like.toml")),
    ("hedge_shrub", include_str!("../species/hedge_shrub.toml")),
    (
        "heliconia_like",
        include_str!("../species/heliconia_like.toml"),
    ),
    ("ivy_like", include_str!("../species/ivy_like.toml")),
    (
        "jade_plant_like",
        include_str!("../species/jade_plant_like.toml"),
    ),
    ("kelp_like", include_str!("../species/kelp_like.toml")),
    ("lantana_like", include_str!("../species/lantana_like.toml")),
    ("larch_like", include_str!("../species/larch_like.toml")),
    (
        "lavender_like",
        include_str!("../species/lavender_like.toml"),
    ),
    (
        "lily_of_the_valley_like",
        include_str!("../species/lily_of_the_valley_like.toml"),
    ),
    (
        "low_forked_maple_like",
        include_str!("../species/low_forked_maple_like.toml"),
    ),
    ("maple_like", include_str!("../species/maple_like.toml")),
    (
        "maple_like_rooted",
        include_str!("../species/maple_like_rooted.toml"),
    ),
    (
        "meadow_grass_like",
        include_str!("../species/meadow_grass_like.toml"),
    ),
    (
        "mistletoe_like",
        include_str!("../species/mistletoe_like.toml"),
    ),
    (
        "monstera_like",
        include_str!("../species/monstera_like.toml"),
    ),
    (
        "moth_orchid_like",
        include_str!("../species/moth_orchid_like.toml"),
    ),
    ("oak_like", include_str!("../species/oak_like.toml")),
    (
        "oak_like_rooted",
        include_str!("../species/oak_like_rooted.toml"),
    ),
    (
        "old_cedar_hedge_like",
        include_str!("../species/old_cedar_hedge_like.toml"),
    ),
    ("old_oak_like", include_str!("../species/old_oak_like.toml")),
    (
        "open_grown_broadleaf",
        include_str!("../species/open_grown_broadleaf.toml"),
    ),
    (
        "oxeye_daisy_like",
        include_str!("../species/oxeye_daisy_like.toml"),
    ),
    ("palm_like", include_str!("../species/palm_like.toml")),
    (
        "palm_like_rooted",
        include_str!("../species/palm_like_rooted.toml"),
    ),
    (
        "parlor_palm_like",
        include_str!("../species/parlor_palm_like.toml"),
    ),
    (
        "peace_lily_like",
        include_str!("../species/peace_lily_like.toml"),
    ),
    (
        "philodendron_like",
        include_str!("../species/philodendron_like.toml"),
    ),
    ("pilea_like", include_str!("../species/pilea_like.toml")),
    ("pine_like", include_str!("../species/pine_like.toml")),
    ("poplar_like", include_str!("../species/poplar_like.toml")),
    ("poppy_like", include_str!("../species/poppy_like.toml")),
    ("pothos_like", include_str!("../species/pothos_like.toml")),
    ("reed_like", include_str!("../species/reed_like.toml")),
    (
        "ribbon_grass_like",
        include_str!("../species/ribbon_grass_like.toml"),
    ),
    ("rosette_herb", include_str!("../species/rosette_herb.toml")),
    (
        "rubber_plant_like",
        include_str!("../species/rubber_plant_like.toml"),
    ),
    ("sapling", include_str!("../species/sapling.toml")),
    (
        "sargassum_like",
        include_str!("../species/sargassum_like.toml"),
    ),
    (
        "savanna_grass_like",
        include_str!("../species/savanna_grass_like.toml"),
    ),
    ("sea_fan_like", include_str!("../species/sea_fan_like.toml")),
    (
        "seagrass_like",
        include_str!("../species/seagrass_like.toml"),
    ),
    ("shrub", include_str!("../species/shrub.toml")),
    (
        "skirted_spruce_like",
        include_str!("../species/skirted_spruce_like.toml"),
    ),
    (
        "snake_plant_like",
        include_str!("../species/snake_plant_like.toml"),
    ),
    (
        "spider_plant_like",
        include_str!("../species/spider_plant_like.toml"),
    ),
    (
        "spreading_decurrent",
        include_str!("../species/spreading_decurrent.toml"),
    ),
    (
        "spreading_shrub",
        include_str!("../species/spreading_shrub.toml"),
    ),
    ("spruce_like", include_str!("../species/spruce_like.toml")),
    (
        "spruce_like_rooted",
        include_str!("../species/spruce_like_rooted.toml"),
    ),
    (
        "staghorn_coral_like",
        include_str!("../species/staghorn_coral_like.toml"),
    ),
    (
        "stitchwort_like",
        include_str!("../species/stitchwort_like.toml"),
    ),
    (
        "table_coral_like",
        include_str!("../species/table_coral_like.toml"),
    ),
    (
        "thicket_shrub",
        include_str!("../species/thicket_shrub.toml"),
    ),
    (
        "tube_sponge_like",
        include_str!("../species/tube_sponge_like.toml"),
    ),
    (
        "umbrella_plant_like",
        include_str!("../species/umbrella_plant_like.toml"),
    ),
    (
        "upright_shrub",
        include_str!("../species/upright_shrub.toml"),
    ),
    ("vine_like", include_str!("../species/vine_like.toml")),
    (
        "wall_creeper_like",
        include_str!("../species/wall_creeper_like.toml"),
    ),
    (
        "water_lily_like",
        include_str!("../species/water_lily_like.toml"),
    ),
    (
        "waterweed_like",
        include_str!("../species/waterweed_like.toml"),
    ),
    (
        "weeping_fig_like",
        include_str!("../species/weeping_fig_like.toml"),
    ),
    (
        "white_cedar_like",
        include_str!("../species/white_cedar_like.toml"),
    ),
    (
        "wild_barley_like",
        include_str!("../species/wild_barley_like.toml"),
    ),
    (
        "wild_cedar_like",
        include_str!("../species/wild_cedar_like.toml"),
    ),
    ("willow_like", include_str!("../species/willow_like.toml")),
    (
        "wood_anemone_like",
        include_str!("../species/wood_anemone_like.toml"),
    ),
    (
        "wood_sedge_like",
        include_str!("../species/wood_sedge_like.toml"),
    ),
    (
        "zz_plant_like",
        include_str!("../species/zz_plant_like.toml"),
    ),
];

/// Name and TOML text of every built-in preset, sorted by name.
#[must_use]
pub const fn presets() -> &'static [(&'static str, &'static str)] {
    PRESETS
}

/// TOML text of the preset `name`.
#[must_use]
pub fn preset_toml(name: &str) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(preset, _)| *preset == name)
        .map(|(_, text)| *text)
}

/// The parsed preset `name`, or `None` if there is no such preset.
///
/// # Panics
///
/// Panics if the embedded file is not a valid species, which the tests of this crate
/// rule out.
#[must_use]
pub fn preset(name: &str) -> Option<Species> {
    preset_toml(name).map(|text| {
        Species::from_toml_str(text)
            .unwrap_or_else(|error| panic!("built-in preset `{name}` is invalid: {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::{preset, preset_toml, presets};

    #[test]
    fn presets_are_sorted_valid_and_found_by_name() {
        let names: Vec<&str> = presets().iter().map(|(name, _)| *name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(names, sorted);
        for name in names {
            assert!(preset(name).is_some());
            assert!(preset_toml(name).is_some());
        }
        assert!(preset("no such preset").is_none());
    }
}
