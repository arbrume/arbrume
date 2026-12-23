// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! Species of an ecosystem: the upstream preset file, read as it is
//! (`ecosystem-data.h`, `ecosystem-data.cpp`).
//!
//! A preset is a JSON object `{"ObjectsCollection": [species, ...]}`. Every key of
//! `PlantData::SaveSpeciesParam` is kept under its upstream name; a missing number reads
//! as 0 and a missing flag as `false`, like `QJsonValue::toDouble` and `toBool`. The
//! allometry table a preset names (`allometryFile`) is not read: the simulation and the
//! tree list only use the slopes stored in the preset itself.

use arbrume_core::math::DetMath;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::EcosystemError;

/// A light interference pattern: the shade a tree of some height casts on its neighbours.
#[derive(Debug, Clone, PartialEq)]
pub struct Lip {
    /// Height of the tree the pattern was computed for, in meters.
    pub height: f64,
    /// Width and height of the square patch, in cells of 2 m.
    pub size: usize,
    /// Share of the light removed per cell, row-major, `size * size` values in `[0, 1]`.
    pub values: Vec<f32>,
}

/// One species of a preset (`SpeciesParam` and the scalar part of `Allometry`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlantData {
    /// Key of the species: the name of its folder of light interference patterns.
    pub species: String,
    /// Display name.
    pub name: String,
    /// Display colour, `#rrggbb`.
    pub color: String,
    /// Name of the upstream 3D model.
    pub model: String,
    /// Height of the upstream 3D model, in meters.
    #[serde(rename = "hModel")]
    pub h_model: f64,
    /// Allometry table, relative to the preset.
    #[serde(rename = "allometryFile")]
    pub allometry_file: String,
    /// Maximum attainable height, in meters.
    pub hmax: f64,
    /// Growth function parameter.
    pub q: f64,
    /// Seed dispersal: short distance scale, in meters.
    pub k1: f64,
    /// Seed dispersal: long distance scale, in meters.
    pub k2: f64,
    /// Seed dispersal: share of the long distance kernel.
    pub k3: f64,
    /// Response to sunlight: optimum.
    pub c_s: f64,
    /// Response to sunlight: range.
    pub r_s: f64,
    /// Response to moisture: optimum.
    pub c_m: f64,
    /// Response to moisture: range.
    pub r_m: f64,
    /// Response to temperature: optimum.
    pub c_t: f64,
    /// Response to temperature: range.
    pub r_t: f64,
    /// Response to slope: optimum, in radians.
    pub c_sl: f64,
    /// Response to slope: range, in radians.
    pub r_sl: f64,
    /// Growth rate.
    pub gr: f64,
    /// Share of the individuals that reach the maximum age.
    pub pa_max: f64,
    /// Maximum age.
    pub a_max: f64,
    /// Maximum stress value.
    pub a: f64,
    /// Crown transparency.
    pub ct: f64,
    /// Nine months of growth instead of six.
    #[serde(rename = "longGrowthSeason")]
    pub long_growth_season: bool,
    /// Takes part in the simulation.
    pub enabled: bool,
    /// Browsing probability.
    pub p_b: f64,
    /// Allometry: parameter of the growth function of the nominal age.
    #[serde(rename = "qVal")]
    pub q_val: f64,
    /// Allometry: stand density index.
    pub sdi: f64,
    /// Allometry: largest canopy radius, in meters.
    #[serde(rename = "radMax")]
    pub rad_max: f64,
    /// Allometry: largest diameter at breast height, in meters.
    #[serde(rename = "dbhMax")]
    pub dbh_max: f64,
    /// Allometry: canopy radius per meter of height.
    #[serde(rename = "radSlope")]
    pub rad_slope: f64,
    /// Allometry: diameter at breast height per year of allometric age, in meters.
    #[serde(rename = "dbhSlope")]
    pub dbh_slope: f64,
    /// Boost image, relative to the preset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boost: Option<String>,
    /// Light interference patterns by increasing height, one per 5 m of height.
    #[serde(skip)]
    pub lips: Vec<Lip>,
}

impl PlantData {
    /// Height in meters at the nominal age `age` (`SpeciesParam::GrowthFunction`).
    #[must_use]
    pub fn growth_function(&self, age: f64) -> f64 {
        ((2.0 / (1.0 + ((age / self.a_max) * self.q).det_exp())) - 1.0) * self.hmax
    }

    /// `Allometry::InvGrowthFn`.
    #[must_use]
    pub fn inv_growth_fn(&self, n: f64) -> f64 {
        -((1.0 - n) / (n + 1.0)).det_ln() / self.q_val
    }

    /// Normalised allometric age of a tree of `height` meters (`Allometry::GetAllomAge`).
    #[must_use]
    pub fn get_allom_age(&self, height: f64) -> f64 {
        self.inv_growth_fn(height / self.hmax)
    }

    /// Canopy radius in meters at `height` meters (`Allometry::GetCanopyRadius`).
    #[must_use]
    pub fn get_canopy_radius(&self, height: f64) -> f64 {
        height * self.rad_slope
    }

    /// Diameter at breast height in meters at the allometric age `n` (`Allometry::GetDBH`).
    #[must_use]
    pub fn get_dbh(&self, n: f64) -> f64 {
        n * self.a_max * self.dbh_slope
    }

    /// Saplings on a cell of 4 m2 at a diameter of `dbh` meters
    /// (`Allometry::GetNumTreesPer4m2`).
    #[must_use]
    pub fn get_num_trees_per_4m2(&self, dbh: f64) -> f64 {
        let d_in = dbh * 100.0 / 2.54;
        (self.sdi / (d_in / 10.0).det_powf(1.605)) * (4.0 / 4046.86)
    }
}

/// The species of a simulation, in the order of the preset (`EcosystemData`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EcosystemData {
    /// The species.
    #[serde(rename = "ObjectsCollection")]
    pub plants: Vec<PlantData>,
}

impl EcosystemData {
    /// The species of a preset in JSON (`EcosystemData::LoadSpeciesParam`).
    ///
    /// # Errors
    /// [`EcosystemError::Preset`] when the text is not a preset.
    pub fn from_json(text: &str) -> Result<Self, EcosystemError> {
        serde_json::from_str(text).map_err(|e| EcosystemError::Preset(e.to_string()))
    }

    /// The species of a preset file.
    ///
    /// # Errors
    /// [`EcosystemError::Io`] when the file cannot be read, [`EcosystemError::Preset`] when
    /// it is not a preset.
    pub fn from_path(path: &Path) -> Result<Self, EcosystemError> {
        let text = std::fs::read_to_string(path).map_err(|e| EcosystemError::io(path, &e))?;
        Self::from_json(&text)
    }

    /// The preset as JSON, with the upstream keys (`EcosystemData::SaveSpeciesParam`).
    ///
    /// # Errors
    /// [`EcosystemError::Preset`] when a number is not finite.
    pub fn to_json(&self) -> Result<String, EcosystemError> {
        serde_json::to_string_pretty(self).map_err(|e| EcosystemError::Preset(e.to_string()))
    }

    /// Number of species (`EcosystemData::size`).
    #[must_use]
    pub fn size(&self) -> usize {
        self.plants.len()
    }
}

impl EcosystemData {
    /// Reads the light interference patterns of every species from `dir/<species>/`, files
    /// named `lip_<height>_...png`, sorted by height (`EcosystemData::LoadLIPs`). A species
    /// without a folder keeps no pattern and casts no shade.
    ///
    /// # Errors
    /// [`EcosystemError::Io`] when a folder or an image cannot be read,
    /// [`EcosystemError::Preset`] for a file name without a height or a patch that is not
    /// square.
    pub fn load_lips(&mut self, dir: &Path) -> Result<(), EcosystemError> {
        for plant in &mut self.plants {
            let folder = dir.join(&plant.species);
            if !folder.is_dir() {
                continue;
            }
            plant.lips.clear();
            let entries =
                std::fs::read_dir(&folder).map_err(|e| EcosystemError::io(&folder, &e))?;
            for entry in entries {
                let path = entry.map_err(|e| EcosystemError::io(&folder, &e))?.path();
                if path.is_file() {
                    plant.lips.push(read_lip(&path)?);
                }
            }
            plant.lips.sort_by(|a, b| a.height.total_cmp(&b.height));
        }
        Ok(())
    }
}

/// One pattern from its image: the height is the second `_` separated field of the name.
fn read_lip(path: &Path) -> Result<Lip, EcosystemError> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let height = name.split('_').nth(1).and_then(|h| h.parse().ok());
    let bad = |what: &str| EcosystemError::Preset(format!("{}: {what}", path.display()));
    let height = height.ok_or_else(|| bad("no height in the file name"))?;
    let (nx, ny, gray) = crate::resource_map::read_gray_png(path)?;
    if nx != ny {
        return Err(bad("the patch is not square"));
    }
    let values = gray.iter().map(|v| *v as f32).collect();
    Ok(Lip {
        height,
        size: nx,
        values,
    })
}
