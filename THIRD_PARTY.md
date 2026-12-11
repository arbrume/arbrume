# Third-party notices

Arbrume is licensed GPL-3.0-or-later (`LICENSE`). Parts of it derive from other works,
used under their own licences, which are compatible with the GPL.

## GPUEcosys

`crates/arbrume-ecosystem` is a port of GPUEcosys, the authors' implementation of
"Interactive Control of Large-Scale Ecosystem Simulation" (Louis-Itty, Peytavie, Gain,
Guérin, Argudo and Galin, ACM Transactions on Graphics, 2026). The files under
`crates/arbrume-ecosystem/shaders/` are upstream files; the Rust files that carry the
notice "Copyright (c) 2026 Arches Research Group" are translations of upstream C++ and
GLSL. `crates/arbrume-ecosystem/UPSTREAM.md` lists the commit and the correspondence. No
upstream data file (terrain, abiotic map, light pattern, allometry table, preset) is
included.

```text
MIT License

Copyright (c) 2026 Arches Research Group

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## SIMD vectors and the exponential

`crates/arbrume-ecosystem` evaluates its response functions with the `wide` crate
(Zlib OR Apache-2.0 OR MIT, compatible with the GPL), fetched by Cargo like the other
dependencies. The exponential in `crates/arbrume-ecosystem/src/response.rs` uses the
published polynomial coefficients of `expf` from the Cephes math library by Stephen L.
Moshier.

## ruzstd

`crates/arbrume-texture` compresses the levels of its KTX2 mip chains with the Zstandard
encoder of the `ruzstd` crate (version 0.9, <https://github.com/KillingSpark/zstd-rs>), a
crates.io dependency under the MIT License:

```text
MIT License

Copyright (c) 2019 Moritz Borcherding

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
