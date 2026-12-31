//! Snow from the command line: `--snow` and `--snow-modulus` (docs/snow.md).

use arbrume_gen::Snow;
use clap::Args;

use crate::error::CliError;

/// Pascals in a gigapascal.
const GIGA: f32 = 1e9;

/// The snow options of `gen` and `sheet`.
#[derive(Debug, Clone, Default, Args)]
pub struct SnowArgs {
    /// Snow resting on a level surface under the open sky, in kg/m² (1 kg/m² is 1 mm of
    /// water): it bends the branches of every plant (docs/snow.md).
    #[arg(long, value_name = "KG_PER_M2")]
    pub snow: Option<f32>,
    /// Young's modulus of the branches under the snow, in `GPa` [default: 3].
    #[arg(long, value_name = "GPA", requires = "snow")]
    pub snow_modulus: Option<f32>,
}

impl SnowArgs {
    /// The snow asked for, if any.
    ///
    /// # Errors
    ///
    /// A usage error for values out of their domain.
    pub fn snow(&self) -> Result<Option<Snow>, CliError> {
        let Some(load) = self.snow else {
            return Ok(None);
        };
        let mut snow = Snow::new(load);
        if let Some(modulus) = self.snow_modulus {
            snow.young_modulus = modulus * GIGA;
        }
        snow.validate()
            .map_err(|reason| CliError::usage(format!("--snow: {reason}")))?;
        Ok(Some(snow))
    }
}

#[cfg(test)]
mod tests {
    use super::SnowArgs;

    #[test]
    fn options_give_the_snow_in_si_units() {
        assert!(SnowArgs::default().snow().unwrap().is_none());
        let args = |snow, snow_modulus| SnowArgs { snow, snow_modulus };
        let snow = args(Some(12.0), Some(2.0)).snow().unwrap().unwrap();
        assert!((snow.load - 12.0).abs() < 1e-6 && (snow.young_modulus - 2e9).abs() < 1e3);
        assert!(args(Some(-1.0), None).snow().is_err());
        assert!(args(Some(1.0), Some(0.0)).snow().is_err());
    }
}
