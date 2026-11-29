# The GPU side of Atrament (docs/ATRAMENT.md "The GPU renderer"): a Scene as instanced batches
# (GpuFrameBuilder, shared by every GPU renderer — the Qt host's QRhi one and the standalone
# WebGPU one) and, where webgpu.h is found, the standalone WebGPU renderer. No Qt (D2).
brulion_add_atrament_module(gpu
    SOURCES gpuframe.cpp gpuframe.h
    DEPS scene)
