// Copyright (c) 2026 Arches Research Group. MIT licence, see shaders/LICENSE. Upstream file: AppGPUEcoSim/Shaders/include/common.glsl
int flatten (ivec2 uv)
{
	return uv.x + nx * uv.y;
}

