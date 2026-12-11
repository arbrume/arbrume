//! Upstream GLSL compute shaders, adapted mechanically for Vulkan-style binding rules.
//!
//! The files under `shaders/` are the upstream sources, unchanged but for one licence line.
//! [`assemble`] applies the edits that the original `GLShader::InitializeWithIncludes` and the
//! OpenGL binding model made implicit:
//!
//! 1. `#include <include/x.glsl>` lines are replaced by the file.
//! 2. `#version 430 core` becomes `#version 450`, followed by the `COMPUTE_SHADER` and
//!    `nbSpecies` definitions the original injected.
//! 3. Loose `uniform int|float name;` declarations move into one block
//!    `Uniforms` (set 2, binding 0), in order of appearance; the host fills it by name.
//! 4. Image bindings get `set = 0` and storage buffers `set = 1`, because OpenGL numbers
//!    them separately and Vulkan does not.
//! 5. The lines of [`PATCHES`] are replaced: constructs a shader compiler mistranslates.
//! 6. With [`ImageAccess::ReadWrite`], the `readonly` and `writeonly` qualifiers of the
//!    images are dropped.
//! 7. After parsing, `barrier()` is narrowed to work group memory ([`PassShader::new`]).

use std::collections::HashMap;
use std::fmt::Write as _;

use wgpu::naga;

use crate::error::EcosystemError;

/// Bind group of the images.
pub const IMAGE_SET: u32 = 0;
/// Bind group of the storage buffers.
pub const BUFFER_SET: u32 = 1;
/// Bind group of the uniform block.
pub const UNIFORM_SET: u32 = 2;

/// How the images of a pass are declared.
///
/// wgpu 31 on Direct3D 12 puts a barrier between two passes that use the same storage
/// image only when the first one bound it read-write: a `writeonly` image read by the next
/// pass as `readonly` (`seedCount`, written by `compute_seedsource.glsl` and read by
/// `compute_sprob.glsl`) has no barrier, and the reads can see the texels of the previous
/// year. Binding every image read-write gives each hand-off its barrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageAccess {
    /// As upstream declares them.
    Declared,
    /// Every image read-write.
    ReadWrite,
}

/// Every upstream compute shader the graphics backend runs.
pub const PASSES: [&str; 9] = [
    "compute_canopy.glsl",
    "compute_stamp.glsl",
    "compute_lif.glsl",
    "compute_regenLayers.glsl",
    "compute_individuals.glsl",
    "compute_seeding.glsl",
    "compute_seedsource.glsl",
    "compute_sprob.glsl",
    "compute_fire.glsl",
];

/// Upstream sources by path relative to `shaders/`.
const SOURCES: &[(&str, &str)] = &[
    (
        "include/common.glsl",
        include_str!("../../shaders/include/common.glsl"),
    ),
    (
        "include/data.glsl",
        include_str!("../../shaders/include/data.glsl"),
    ),
    (
        "include/encoding.glsl",
        include_str!("../../shaders/include/encoding.glsl"),
    ),
    (
        "include/lip.glsl",
        include_str!("../../shaders/include/lip.glsl"),
    ),
    (
        "include/random.glsl",
        include_str!("../../shaders/include/random.glsl"),
    ),
    (
        "include/species.glsl",
        include_str!("../../shaders/include/species.glsl"),
    ),
    (
        "include/vigor.glsl",
        include_str!("../../shaders/include/vigor.glsl"),
    ),
    (
        "compute_canopy.glsl",
        include_str!("../../shaders/compute_canopy.glsl"),
    ),
    (
        "compute_stamp.glsl",
        include_str!("../../shaders/compute_stamp.glsl"),
    ),
    (
        "compute_lif.glsl",
        include_str!("../../shaders/compute_lif.glsl"),
    ),
    (
        "compute_regenLayers.glsl",
        include_str!("../../shaders/compute_regenLayers.glsl"),
    ),
    (
        "compute_individuals.glsl",
        include_str!("../../shaders/compute_individuals.glsl"),
    ),
    (
        "compute_seeding.glsl",
        include_str!("../../shaders/compute_seeding.glsl"),
    ),
    (
        "compute_seedsource.glsl",
        include_str!("../../shaders/compute_seedsource.glsl"),
    ),
    (
        "compute_sprob.glsl",
        include_str!("../../shaders/compute_sprob.glsl"),
    ),
    (
        "compute_fire.glsl",
        include_str!("../../shaders/compute_fire.glsl"),
    ),
];

/// One replaced line: the file, the upstream line without its indentation, and ours.
type Patch = (&'static str, &'static str, &'static str);

/// Lines that some shader compiler mistranslates, with their replacement.
///
/// - naga does not convert an integer literal to `float` in a `return`.
/// - A burning cell of `compute_fire.glsl` becomes burned and empty with two
///   read-modify-write calls on the same `species` texel. FXC, the default compiler of wgpu
///   on Direct3D 12, loses the first store, and the cell stays burning. Both calls write
///   `BURNED << 6 | 63` whatever the texel held, so one store does the same.
const PATCHES: &[Patch] = &[
    ("include/lip.glsl", "return 0;", "return 0.0;"),
    (
        "include/vigor.glsl",
        "if (h < avg * 0.8) return 1;",
        "if (h < avg * 0.8) return 1.0;",
    ),
    ("include/vigor.glsl", "return 1;", "return 1.0;"),
    (
        "compute_fire.glsl",
        "encodeBurnFlag(uv, BURNED);",
        "imageStore(species, uv, uvec4((uint(BURNED) << 6) | 63u, 0, 0, 0));",
    ),
    (
        "compute_fire.glsl",
        "encodeSpecies(uv, 63);",
        "// species 63 (empty) is in the store above",
    ),
];

/// The upstream text of `path`.
///
/// # Panics
/// When `path` is not one of the embedded files.
fn source(path: &str) -> &'static str {
    SOURCES
        .iter()
        .find(|(name, _)| *name == path)
        .map_or_else(|| panic!("unknown shader {path}"), |(_, text)| *text)
}

/// The path of an `#include <path>` line.
fn include_path(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("#include")?.trim();
    rest.strip_prefix('<')?.strip_suffix('>')
}

/// The declaration `(type, name)` of a loose `uniform int|float name;` line.
fn loose_uniform(line: &str) -> Option<(&str, &str)> {
    let code = line.split("//").next()?.trim();
    let rest = code.strip_prefix("uniform ")?.strip_suffix(';')?;
    let mut words = rest.split_whitespace();
    let (ty, name) = (words.next()?, words.next()?);
    (matches!(ty, "int" | "float") && words.next().is_none()).then_some((ty, name))
}

/// The lines of `path` after its licence line, patched.
///
/// # Panics
/// When a patch no longer finds its upstream line: the patch table needs a review.
fn patched(path: &str) -> Vec<String> {
    let mut lines: Vec<String> = source(path).lines().skip(1).map(str::to_owned).collect();
    for (_, from, to) in PATCHES.iter().filter(|(file, _, _)| *file == path) {
        let mut hits = 0;
        for line in lines.iter_mut().filter(|l| l.trim() == *from) {
            *line = line.replace(from, to);
            hits += 1;
        }
        assert!(hits > 0, "{path}: no line `{from}` to patch");
    }
    lines
}

/// `file` with its includes expanded.
fn expand(file: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in patched(file) {
        match include_path(&line) {
            Some(path) => lines.extend(patched(path)),
            None => lines.push(line),
        }
    }
    lines
}

/// The GLSL 450 text of the upstream compute shader `file` for `nb_species` species.
///
/// # Panics
/// When `file` is not an upstream shader, or a patch no longer applies.
#[must_use]
pub fn assemble(file: &str, nb_species: usize, access: ImageAccess) -> String {
    let lines = expand(file);
    let uniforms: Vec<_> = lines.iter().filter_map(|l| loose_uniform(l)).collect();
    let mut out = String::from("#version 450\n#define COMPUTE_SHADER\n");
    let _ = writeln!(out, "#define nbSpecies {nb_species}");
    if !uniforms.is_empty() {
        let _ = writeln!(
            out,
            "layout (std140, set = {UNIFORM_SET}, binding = 0) uniform Uniforms\n{{"
        );
        for (ty, name) in &uniforms {
            let _ = writeln!(out, "    {ty} {name};");
        }
        out.push_str("};\n");
    }
    let image = format!("layout (set = {IMAGE_SET}, binding = ");
    let buffer = format!("layout (std430, set = {BUFFER_SET}, binding = ");
    let body = lines.iter().skip_while(|l| !l.starts_with("#version"));
    for line in body.skip(1).filter(|l| loose_uniform(l).is_none()) {
        let mut line = line
            .replace("layout (binding = ", &image)
            .replace("layout (std430, binding = ", &buffer);
        if access == ImageAccess::ReadWrite && line.starts_with(&image) {
            line = line
                .replace(") readonly uniform ", ") uniform ")
                .replace(") writeonly uniform ", ") uniform ");
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// A uniform of the block `Uniforms`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniformMember {
    /// Upstream name.
    pub name: String,
    /// Byte offset in the block.
    pub offset: u32,
    /// `float` rather than `int`.
    pub is_float: bool,
}

/// A parsed pass: the module and what its entry point binds.
#[derive(Debug)]
pub struct PassShader {
    /// Upstream file name.
    pub file: &'static str,
    /// The module, validated.
    pub module: naga::Module,
    /// Images the entry point uses: `(name, binding)` in [`IMAGE_SET`].
    pub images: Vec<(String, u32)>,
    /// How the entry point may access each of its images: `(name, access)`.
    pub image_access: Vec<(String, naga::StorageAccess)>,
    /// Storage buffers the entry point uses: `(name of the array, binding)` in
    /// [`BUFFER_SET`].
    pub buffers: Vec<(String, u32)>,
    /// Members of the uniform block.
    pub uniforms: Vec<UniformMember>,
    /// Size of the uniform block, in bytes.
    pub uniform_span: u32,
}

/// Narrows every `barrier()` of `block` to work group memory.
///
/// The GLSL front end of naga lowers `barrier()` to a barrier over everything, subgroups
/// included, which asks for a capability no pass needs: the upstream barriers only order
/// accesses to `shared` variables.
fn narrow_barriers(block: &mut naga::Block) {
    for statement in block.iter_mut() {
        match statement {
            naga::Statement::ControlBarrier(barrier) => *barrier = naga::Barrier::WORK_GROUP,
            naga::Statement::Block(inner) => narrow_barriers(inner),
            naga::Statement::If { accept, reject, .. } => {
                narrow_barriers(accept);
                narrow_barriers(reject);
            }
            naga::Statement::Switch { cases, .. } => {
                for case in cases {
                    narrow_barriers(&mut case.body);
                }
            }
            naga::Statement::Loop {
                body, continuing, ..
            } => {
                narrow_barriers(body);
                narrow_barriers(continuing);
            }
            _ => {}
        }
    }
}

impl PassShader {
    /// Parses and validates the upstream shader `file` for `nb_species` species.
    ///
    /// # Errors
    /// [`EcosystemError::Gpu`] with the messages of naga when the shader does not parse or
    /// validate.
    pub fn new(
        file: &'static str,
        nb_species: usize,
        access: ImageAccess,
    ) -> Result<Self, EcosystemError> {
        let text = assemble(file, nb_species, access);
        let fail = |what: String| EcosystemError::Gpu(format!("{file}: {what}"));
        let options = naga::front::glsl::Options::from(naga::ShaderStage::Compute);
        let mut module = naga::front::glsl::Frontend::default()
            .parse(&options, &text)
            .map_err(|e| fail(e.emit_to_string(&text)))?;
        for (_, function) in module.functions.iter_mut() {
            narrow_barriers(&mut function.body);
        }
        for entry in &mut module.entry_points {
            narrow_barriers(&mut entry.function.body);
        }
        let flags = naga::valid::ValidationFlags::all();
        let capabilities = naga::valid::Capabilities::empty();
        let info = naga::valid::Validator::new(flags, capabilities)
            .validate(&module)
            .map_err(|e| fail(e.emit_to_string(&text)))?;
        let mut shader = Self {
            file,
            images: Vec::new(),
            image_access: Vec::new(),
            buffers: Vec::new(),
            uniforms: Vec::new(),
            uniform_span: 0,
            module,
        };
        shader.reflect(&info);
        Ok(shader)
    }

    /// Lists the bindings the entry point uses.
    fn reflect(&mut self, info: &naga::valid::ModuleInfo) {
        let uses = info.get_entry_point(0);
        for (handle, global) in self.module.global_variables.iter() {
            let Some(binding) = global.binding.as_ref().filter(|_| !uses[handle].is_empty()) else {
                continue;
            };
            let ty = &self.module.types[global.ty].inner;
            match (binding.group, ty) {
                (IMAGE_SET, _) => {
                    let name = global.name.clone().unwrap_or_default();
                    if let naga::TypeInner::Image {
                        class: naga::ImageClass::Storage { access, .. },
                        ..
                    } = ty
                    {
                        self.image_access.push((name.clone(), *access));
                    }
                    self.images.push((name, binding.binding));
                }
                (BUFFER_SET, naga::TypeInner::Struct { members, .. }) => {
                    let name = members.first().and_then(|m| m.name.clone());
                    self.buffers
                        .push((name.unwrap_or_default(), binding.binding));
                }
                (UNIFORM_SET, naga::TypeInner::Struct { members, span }) => {
                    self.uniform_span = *span;
                    self.uniforms = members.iter().map(|m| self.uniform(m)).collect();
                }
                _ => {}
            }
        }
    }

    /// The description of one member of the uniform block.
    fn uniform(&self, member: &naga::StructMember) -> UniformMember {
        let float = naga::TypeInner::Scalar(naga::Scalar::F32);
        UniformMember {
            name: member.name.clone().unwrap_or_default(),
            offset: member.offset,
            is_float: self.module.types[member.ty].inner == float,
        }
    }
}

/// The accesses the passes of [`PASSES`] bind each image with (with `access` applied),
/// one entry per distinct access.
///
/// # Errors
/// [`EcosystemError::Gpu`] when a pass does not parse or validate.
pub fn image_accesses(
    nb_species: usize,
    access: ImageAccess,
) -> Result<HashMap<String, Vec<naga::StorageAccess>>, EcosystemError> {
    let mut accesses: HashMap<String, Vec<naga::StorageAccess>> = HashMap::new();
    for file in PASSES {
        for (name, used) in PassShader::new(file, nb_species, access)?.image_access {
            let list = accesses.entry(name).or_default();
            if !list.contains(&used) {
                list.push(used);
            }
        }
    }
    Ok(accesses)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 9] = PASSES;

    #[test]
    fn every_pass_parses_and_validates() {
        for file in FILES {
            let shader =
                PassShader::new(file, 7, ImageAccess::Declared).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                shader.module.entry_points[0].workgroup_size,
                [8, 8, 1],
                "{file}"
            );
            assert!(shader.uniforms.iter().any(|u| u.name == "nx"), "{file}");
        }
    }

    #[test]
    fn bindings_are_reflected_by_name() {
        let lif = PassShader::new("compute_lif.glsl", 3, ImageAccess::Declared).unwrap();
        let names: Vec<&str> = lif.images.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["species", "lif", "lips", "stamp"]);
        assert_eq!(lif.buffers, [("lipRadius".to_owned(), 1)]);
        let radius = lif.uniforms.iter().find(|u| u.name == "R").unwrap();
        assert!(!radius.is_float);
        let regen = PassShader::new("compute_regenLayers.glsl", 3, ImageAccess::Declared).unwrap();
        assert!(
            regen
                .uniforms
                .iter()
                .find(|u| u.name == "limit")
                .unwrap()
                .is_float
        );
    }

    #[test]
    fn loose_uniforms_move_into_the_block() {
        let text = assemble("compute_seedsource.glsl", 5, ImageAccess::Declared);
        assert!(text.starts_with("#version 450\n#define COMPUTE_SHADER\n#define nbSpecies 5\n"));
        assert!(text.contains(
            "uniform Uniforms\n{\n    int nx;\n    int ny;\n    int gx;\n    int gy;\n};"
        ));
        assert!(!text.contains("\nuniform int"));
        assert!(text.contains(
            "layout (set = 0, binding = 2, r32f) writeonly uniform image2DArray seedCount;"
        ));
        assert!(text.contains("layout (std430, set = 1, binding = 0) readonly buffer Buffer1"));
    }

    #[test]
    fn read_write_access_drops_the_qualifiers_of_images_only() {
        let text = assemble("compute_sprob.glsl", 3, ImageAccess::ReadWrite);
        let image = |rest: &str| format!("layout (set = 0, binding = {rest};");
        assert!(text.contains(&image("0, r32f) uniform image2DArray seedCount")));
        assert!(text.contains(&image("1, r32f) uniform image2DArray sProbs")));
        assert!(text.contains("layout (std430, set = 1, binding = 0) readonly buffer Buffer2"));
        for file in FILES {
            PassShader::new(file, 3, ImageAccess::ReadWrite).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    #[test]
    fn image_accesses_join_the_passes() {
        use naga::StorageAccess as A;
        let rw = A::LOAD | A::STORE;
        let declared = image_accesses(3, ImageAccess::Declared).unwrap();
        assert_eq!(declared["species"], [rw]);
        assert!(declared["age"].contains(&rw));
        assert_eq!(declared["ressources"], [A::LOAD]);
        let mut seed_count = declared["seedCount"].clone();
        seed_count.sort_by_key(A::bits);
        assert_eq!(seed_count, [A::LOAD, A::STORE]);
        let all = image_accesses(3, ImageAccess::ReadWrite).unwrap();
        assert!(all.values().all(|a| *a == [rw]), "{all:?}");
    }
}
